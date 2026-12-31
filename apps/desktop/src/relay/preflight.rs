//! Probe the exact frozen launch payload on the manager thread. Do not
//! expose the request, child stderr, or publishing credentials in the UI.
use super::*;
use orange_program::preflight::{Report, Status};

pub(super) struct Task {
    pub standby: orange_program::standby::Slate,
    pub local_backup: Option<orange_program::scene::Scene>,
    pub video: orange_program::video::Profile,
    pub opening_inputs: crate::production::opening::Opening,
    pub check_only: bool,
    pub end_after_secs: Option<u32>,
    pub result: mpsc::Sender<Report>,
}
#[derive(Default)]
pub(super) struct Panel {
    pending: Option<mpsc::Receiver<Report>>,
    last: Option<Report>,
}
impl Panel {
    pub fn task(
        &mut self,
        check_only: bool,
        end_after_secs: Option<u32>,
        video: orange_program::video::Profile,
        standby: orange_program::standby::Slate,
        local_backup: Option<orange_program::scene::Scene>,
    ) -> Task {
        let (result, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.last = None;
        Task {
            check_only,
            opening_inputs: Default::default(),
            end_after_secs,
            result,
            video,
            standby,
            local_backup,
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, planner: &mut crate::production::capacity::Planner) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(report) => {
                    self.last = Some(report);
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("正在检查本机开播条件…");
                    });
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
            }
        }
        if let Some(report) = &self.last {
            ui.group(|ui| {
                ui.strong(if report.ready() {
                    "上次本机检查 · 未发现阻止启动的问题"
                } else {
                    "上次本机检查 · 请处理未通过项"
                });
                crate::production::audio_plan(ui, report);
                planner.review(ui, report);
                for item in &report.checks {
                    let (state, color) = match item.status {
                        Status::Pass => ("通过", ui.visuals().text_color()),
                        Status::Failed => ("未通过", ui.visuals().error_fg_color),
                        Status::Warning => ("注意", ui.visuals().warn_fg_color),
                    };
                    ui.colored_label(color, format!("{state} · {} · {}", item.label, item.detail));
                }
                ui.weak("结果仅对应上次检查的设置。实际启动前会重新检查，不验证平台账号或网络。");
            });
        }
    }
}

pub(super) fn run(executable: &std::path::Path, payload: &[u8]) -> io::Result<Report> {
    if payload.len() + 16 > 256 * 1024 {
        return Err(io::Error::other("配置过大，请精简房间素材与节目单"));
    }
    let mut child = Command::new(executable)
        .arg("--preflight")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = (|| {
        let mut input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        input.write_all(b"{\"preflight\":")?;
        input.write_all(payload)?;
        input.write_all(b"}\n")?;
        drop(input);
        let output = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let reader = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            output.take(16384).read_to_end(&mut bytes).map(|_| bytes)
        });
        let end = Instant::now() + Duration::from_secs(35);
        loop {
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return Err(io::Error::other(
                        "本机检查失败，请核对媒体进程版本或设备状态",
                    ));
                }
                break;
            }
            if Instant::now() >= end {
                return Err(io::Error::other("检查超时，请核对素材、设备或录像目录"));
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("无法读取开播检查结果"))??;
        serde_json::from_slice(&bytes)
            .map_err(|_| io::Error::other("开播检查响应无效，请检查软件版本"))
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires ORANGE_TEST_MEDIA_WORKER, Windows Media Foundation and local ports"]
    fn desktop_rechecks_before_launch_and_does_not_publish_the_test() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("recordings");
        std::fs::create_dir(&directory).unwrap();
        let sink = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        sink.set_nonblocking(true).unwrap();
        let address = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let manager = Manager {
            executable: std::env::var_os("ORANGE_TEST_MEDIA_WORKER").unwrap().into(),
            input: "127.0.0.1:0".parse().unwrap(),
            address,
            token: "local-only-preflight-testing-123456789".into(),
            ingest_key: "local".into(),
        };
        let test = |check_only, source| {
            let (tx, rx) = mpsc::channel();
            let target = Target {
                server: format!("rtmp://{}/live", sink.local_addr().unwrap()),
                key: "private".into(),
                ..Default::default()
            };
            let launch = Launch {
                id: "a".repeat(32),
                room_id: 1,
                revision: 1,
                title: "本机检查".into(),
                actor_key: "test_pattern".into(),
            };
            let recording = Recording {
                clean: false,
                reserve_mib: orange_program::recording::MIN_RESERVE_MIB,
                keep_recent: None,
                container: Default::default(),
                directory: directory.clone(),
                canvas: Some(Canvas::Landscape),
                segment_seconds: 60,
            };
            let mut opening_inputs = crate::production::opening::Opening::default();
            opening_inputs.picture.cameras = true;
            assert!(opening_inputs.masks.apply(
                orange_program::scene::capture::curtain::regions::Change::Add {
                    canvas: Canvas::Landscape,
                    both: false,
                    rect: orange_program::scene::Rect::FULL
                }
            ));
            opening_inputs.audio.system = true;
            let result = manager.start(
                vec![("one".into(), target)],
                source,
                Some(launch),
                Some(recording),
                Some(Mix::default()),
                Some(Task {
                    opening_inputs,
                    end_after_secs: None,
                    video: Default::default(),
                    standby: Default::default(),
                    local_backup: None,
                    check_only,
                    result: tx,
                }),
            );
            (result, rx.recv_timeout(Duration::from_secs(1)).unwrap())
        };
        let mut scene = Scene::new(1, "Opening".into());
        scene.add(orange_program::scene::Input::Pattern).unwrap();
        let (result, guarded) = test(true, StartSource::Scene(scene, None));
        assert!(result.unwrap().is_none() && guarded.ready(), "{guarded:?}");
        assert!(guarded.checks.iter().any(|c| c.label == "开场输入保护"
            && c.detail.contains("摄像头")
            && c.detail.contains("系统声")
            && c.detail.contains("横屏 1 处")));
        let pattern = || StartSource::Pattern(TestPattern::default());
        let (result, ready) = test(true, pattern());
        assert!(!ready.checks.iter().any(|c| c.label == "开场输入保护"));
        assert!(result.unwrap().is_none() && ready.ready());
        assert!(std::fs::read_dir(&directory).unwrap().next().is_none());
        // The directory changes after a green check, before the actual click.
        std::fs::rename(&directory, root.path().join("unavailable")).unwrap();
        let (result, failed) = test(false, pattern());
        assert!(result.is_err() && !failed.ready());
        assert!(failed.failure().unwrap().contains("目录"));
        assert!(matches!(sink.accept(),Err(e) if e.kind()==io::ErrorKind::WouldBlock));
    }
}
