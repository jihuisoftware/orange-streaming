#[cfg(test)]
mod tests;

// A grant belongs to this foreground process, one route and one verified
// content digest. Never accept source handles from a team API or a scene.
use super::{Output, Result};
use orange_program::scene::{
    Input, Scene,
    capture::{Bindings, Kind, Target},
};
use std::io::{self, IsTerminal, Write};

pub(super) struct Local {
    pub digest: String,
    bindings: Bindings,
}
fn validate_digest(digest: &str) -> Result<()> {
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err("invalid scene digest".into());
    }
    Ok(())
}
impl Local {
    fn select(
        digest: &str,
        scene: &Scene,
        mut choose: impl FnMut(u32, Kind) -> Result<Target>,
    ) -> Result<Self> {
        validate_digest(digest)?;
        let mut bindings = Bindings::new();
        for layer in scene.layers.iter().filter(|l| l.needs_capture()) {
            if let Input::Capture { source, .. } = &layer.input {
                bindings.insert(layer.id, choose(layer.id, *source)?);
            }
        }
        if bindings.is_empty() {
            return Err("该场景没有需要绑定的可见采集层".into());
        }
        scene.clone().bind(bindings.clone())?;
        Ok(Self {
            digest: digest.into(),
            bindings,
        })
    }
    pub fn apply(&self, digest: &str, scene: &mut Scene) -> Result<Bindings> {
        if self.digest != digest {
            return Err("no local grant for this scene".into());
        }
        for layer in &mut scene.layers {
            if let Input::Capture {
                standby_on_loss, ..
            } = &mut layer.input
            {
                *standby_on_loss = true;
            }
        }
        scene.bind(self.bindings.clone())?;
        Ok(scene.bindings())
    }
}

fn safe_label(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(130)
        .collect()
}
fn answer() -> Result<String> {
    io::stderr().flush()?;
    let mut line = String::new();
    if io::stdin().read_line(&mut line)? == 0 {
        return Err("已取消本机授权".into());
    }
    Ok(line.trim().to_owned())
}

pub(super) fn validate_request(out: &Output, digest: &str) -> Result<()> {
    validate_digest(digest)?;
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Err("绑定采集来源需要在节点本机前台终端交互确认".into());
    }
    if out.scene_protocol < 2 {
        return Err("请更新同目录的媒体程序".into());
    }
    Ok(())
}

pub(super) async fn authorize(
    pool: &deadpool_postgres::Pool,
    out: &Output,
    digest: &str,
) -> Result<Local> {
    validate_request(out, digest)?;
    let team = out.profile.team;
    let pack = crate::scenes::install(
        pool,
        team,
        digest,
        std::sync::Arc::new(tempfile::tempdir()?),
    )
    .await?;
    eprintln!(
        "团队 {team} · 房间 {} · 线路 {} · 场景 {}\n版本 {digest}",
        out.profile.room,
        safe_label(&out.profile.name),
        safe_label(&pack.scene.name)
    );
    eprintln!(
        "本进程运行期间，这条线路上使用此版本的排期均可采集以下画面。团队运营人员可恢复主画面。只选择已获许可的来源。"
    );
    let grant = Local::select(digest, &pack.scene, |layer, source| {
        let label = match source {
            Kind::Display => "显示器（包括通知与其他窗口）",
            Kind::Camera => "摄像头",
            Kind::Window => "单个窗口",
        };
        let options = orange_capture::choices(source)?;
        eprintln!("图层 #{layer} · {label}");
        for (i, item) in options.iter().enumerate() {
            eprintln!("  {}. {}", i + 1, safe_label(&item.label));
        }
        eprint!("输入来源编号，回车取消 > ");
        let i = answer()?
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .ok_or("已取消本机授权")?;
        let item = options.get(i).ok_or("来源编号无效")?;
        eprintln!("图层 #{layer} 已选 {}", safe_label(&item.label));
        Ok(item.target.clone())
    })?;
    eprint!("启动后先显示静音备用。控制台按 Ctrl+C 停止此进程并解除授权。确认请输入 BIND > ");
    if answer()? != "BIND" {
        return Err("未授权，未启动播出节点".into());
    }
    Ok(grant)
}
