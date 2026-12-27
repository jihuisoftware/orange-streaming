//! A replaceable pose request and frame slot keep a stalled renderer off the
//! encoder thread. The first, neutral frame is retained for speech cancellation.
use crate::{Asset, Credit, FrameRequest, Result, Session};
use image::RgbaImage;
use serde_json::Value;
use std::{
    path::PathBuf,
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::watch,
    time::timeout,
};

#[derive(Clone)]
pub struct Frame {
    pub image: Arc<RgbaImage>,
    pub credit: Option<Arc<Credit>>,
    pub pid: u32,
    pub sample: u64,
    pub mouth: u8,
    pub gestures: crate::Gestures,
    pub greeting: bool,
    pub blink: bool,
    strength: Option<u8>,
    at: Instant,
    neutral: Arc<RgbaImage>,
}

impl Frame {
    /// Suppress a delayed action picture once the programme has ended
    /// that action. Never resurrect an older speaking mouth on a stop.
    pub fn for_live(&self, requested: FrameRequest, earliest: u64) -> (Arc<RgbaImage>, bool) {
        if self.mouth != 0 && requested.mouth == 0
            || self.greeting && (!requested.greeting || self.sample < earliest)
            || self.blink && !requested.blink
        {
            return (self.neutral.clone(), false);
        }
        (
            self.image.clone(),
            self.sample >= earliest
                && self.strength != Some(0)
                && self.greeting == requested.greeting
                && self.blink == requested.blink,
        )
    }
    pub fn for_mouth(&self, mouth: u8) -> Arc<RgbaImage> {
        if mouth == 0 && self.mouth != 0 {
            self.neutral.clone()
        } else {
            self.image.clone()
        }
    }
}
#[cfg(test)]
mod tests;
type Response = std::result::Result<Frame, &'static str>;
pub struct Feed {
    requests: watch::Sender<FrameRequest>,
    latest: watch::Receiver<Option<Response>>,
}
pub fn pose(sample: u64, mouth: u8) -> FrameRequest {
    FrameRequest {
        sample_48k: sample,
        mouth,
        blink: sample % 172800 >= 167040,
        greeting: false,
        greeting_ms: 0,
        greeting_strength: None,
    }
}
impl Feed {
    pub fn open(asset: Asset, side: u32) -> Result<Self> {
        let path = std::env::current_exe()?.with_file_name(format!(
            "orange-avatar-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
        Self::launch(path, asset, side)
    }
    pub fn launch(path: PathBuf, asset: Asset, side: u32) -> Result<Self> {
        if !(64..=1280).contains(&side) {
            return Err("角色图层尺寸无效".into());
        }
        let session = Session {
            asset,
            width: side,
            height: side,
            additional: vec![],
        };
        let (requests, mut incoming) = watch::channel(pose(0, 0));
        let (out, latest) = watch::channel(None);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        std::thread::Builder::new()
            .name("transparent-presenter".into())
            .spawn(move || {
                runtime.block_on(async move {
                    loop {
                        tokio::select! {
                            _=out.closed()=>break,
                            result=render(&path,&session,&mut incoming,&out)=>{
                                if result.is_ok(){break;}
                                out.send_replace(Some(Err("角色渲染中断，正在重试")));
                            }
                        }
                        tokio::select! {
                            _=out.closed()=>break,
                            _=tokio::time::sleep(Duration::from_millis(750))=>{}
                        }
                    }
                })
            })?;
        Ok(Self { requests, latest })
    }
    pub fn wait_ready(&self, limit: Duration) -> Result<()> {
        let end = Instant::now() + limit;
        loop {
            if let Some(response) = self.latest.borrow().as_ref() {
                return response.as_ref().map(|_| ()).map_err(|e| (*e).into());
            }
            if Instant::now() >= end {
                return Err("等待角色首帧超时".into());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    pub fn latest(&self) -> Response {
        let frame = self.latest.borrow().clone().ok_or("正在载入角色")??;
        if frame.at.elapsed() > Duration::from_millis(220) {
            return Err("角色画面暂时不可用");
        }
        Ok(frame)
    }
    pub fn request(&self, req: FrameRequest) {
        self.requests.send_replace(req);
    }
}

async fn render(
    path: &std::path::Path,
    session: &Session,
    poses: &mut watch::Receiver<FrameRequest>,
    output: &watch::Sender<Option<Response>>,
) -> Result<()> {
    let mut command = Command::new(path);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command
        .arg("--transparent")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let pid = child.id().ok_or("无渲染进程")?;
    let mut writer = child.stdin.take().ok_or("无渲染输入")?;
    let mut reader = BufReader::new(child.stdout.take().ok_or("无渲染输出")?);
    let mut init = serde_json::to_vec(session)?;
    init.push(b'\n');
    writer.write_all(&init).await?;
    let mut hello = String::new();
    timeout(
        Duration::from_secs(10),
        (&mut reader).take(16384).read_line(&mut hello),
    )
    .await??;
    let h: Value = serde_json::from_str(&hello)?;
    if h["format"] != "RGBA8"
        || h["alpha"] != "straight"
        || h["version"] != 1
        || h["canvases"] != serde_json::json!(session.canvases()?)
    {
        return Err("不兼容的图层渲染器".into());
    }
    let credit = h["credit"]
        .as_str()
        .map(|text| Credit::new(text.into()).map(Arc::new))
        .transpose()?;
    let gestures =
        serde_json::from_value::<crate::Gestures>(h["gestures"].clone()).unwrap_or_default();
    let mut neutral = None;
    loop {
        let first = neutral.is_none();
        let request = if first {
            pose(0, 0)
        } else {
            tokio::select! {
                _=child.wait()=>return Err("角色进程已退出".into()),
                changed=poses.changed()=>if changed.is_err(){return Ok(());}
            }
            *poses.borrow_and_update()
        };
        let mut data = vec![0; (session.width * session.height * 4) as usize];
        let mut packet = serde_json::to_vec(&request)?;
        packet.push(b'\n');
        let stamp = timeout(
            if first {
                Duration::from_secs(4)
            } else {
                Duration::from_millis(600)
            },
            async {
                writer.write_all(&packet).await?;
                let stamp = reader.read_u64_le().await?;
                reader.read_exact(&mut data).await?;
                std::io::Result::Ok(stamp)
            },
        )
        .await??;
        if stamp != request.sample_48k {
            return Err("角色画面时标不符".into());
        }
        let image = Arc::new(
            RgbaImage::from_raw(session.width, session.height, data).ok_or("角色帧不完整")?,
        );
        let neutral = neutral.get_or_insert_with(|| image.clone()).clone();
        output.send_replace(Some(Ok(Frame {
            image,
            neutral,
            credit: credit.clone(),
            pid,
            sample: stamp,
            mouth: request.mouth,
            gestures,
            greeting: request.greeting,
            blink: request.blink,
            strength: request.greeting_strength,
            at: Instant::now(),
        })));
    }
}
