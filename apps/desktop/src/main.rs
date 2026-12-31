#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod characters;
mod compression;
#[cfg(windows)]
mod dialogue;
mod ducking;
#[cfg(any(windows, target_os = "macos"))]
mod history;
#[cfg(any(windows, target_os = "macos"))]
mod listening;
mod loudness;
#[cfg(windows)]
mod microphone;
#[cfg(any(windows, target_os = "macos"))]
mod notices;
mod presenter;
mod programme;
mod publish_target;
#[cfg(windows)]
mod relay;
mod resources;
#[cfg(windows)]
mod room;
#[cfg(windows)]
mod secrets;
mod shortlist;
#[cfg(windows)]
mod speech;
#[cfg(windows)]
mod studio;
#[cfg(any(windows, target_os = "macos"))]
mod team;
mod timecode;
#[cfg(any(windows, target_os = "macos"))]
mod viewing;

#[cfg(not(windows))]
mod relay {
    pub(crate) mod scenes;
    pub(crate) mod transitions;
}
mod production;
mod profile;
mod scene_studio;
mod window_probe;
use eframe::egui;

pub fn install_fonts(ctx: &egui::Context) {
    let Ok(bytes) = orange_program::scene::chinese_font() else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("cjk".into(), egui::FontData::from_owned(bytes).into());
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts.families.entry(family).or_default().push("cjk".into());
    }
    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result {
    let result = run_app();
    if let Err(problem) =
        orange_capture::wait_for_capture_shutdown(std::time::Duration::from_secs(3))
    {
        eprintln!("{problem}");
    }
    result
}

#[cfg(any(windows, target_os = "macos"))]
fn renderer() -> eframe::Renderer {
    if std::env::args_os().any(|a| a == "--opengl") {
        eframe::Renderer::Glow
    } else {
        eframe::Renderer::Wgpu
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn child_window(exe: std::path::PathBuf, mode: &str) -> std::process::Command {
    let mut child = std::process::Command::new(exe);
    child.arg(mode);
    if std::env::args_os().any(|a| a == "--opengl") {
        child.arg("--opengl");
    }
    child
}

fn run_app() -> eframe::Result {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    #[cfg(any(windows, target_os = "macos"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--check-notices")) {
        if args.next().is_some() {
            return Err(eframe::Error::AppCreation(
                "usage: orange-streaming --check-notices".into(),
            ));
        }
        return notices::check().map_err(|e| eframe::Error::AppCreation(e.into()));
    }
    #[cfg(any(windows, target_os = "macos"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--check-media")) {
        return production::worker::trial::media::check(args);
    }
    #[cfg(any(windows, target_os = "macos"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--check-programme")) {
        return production::worker::trial::check(args);
    }
    if let Some(mode @ ("--check-audio" | "--check-microphone")) =
        first.as_deref().and_then(|s| s.to_str())
    {
        let path = args
            .next()
            .filter(|_| args.next().is_none())
            .ok_or_else(|| {
                eframe::Error::AppCreation(
                    format!("usage: orange-streaming {mode} NEW_REPORT.json").into(),
                )
            })?;
        return production::worker::audio_check::run(
            std::path::Path::new(&path),
            mode == "--check-microphone",
        );
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--check-window")) {
        let path = args
            .next()
            .filter(|_| args.next().is_none())
            .ok_or_else(|| {
                eframe::Error::AppCreation(
                    "usage: orange-streaming --check-window NEW_REPORT.json".into(),
                )
            })?;
        return window_probe::run(std::path::Path::new(&path));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--export-blender-kit")) {
        let parent = args
            .next()
            .filter(|_| args.next().is_none())
            .ok_or_else(|| {
                eframe::Error::AppCreation(
                    "usage: orange-streaming --export-blender-kit EXISTING_PARENT".into(),
                )
            })?;
        let folder = orange_avatar::authoring::export_kit(std::path::Path::new(&parent))
            .map_err(eframe::Error::AppCreation)?;
        println!("{}", folder.display());
        return Ok(());
    }
    #[cfg(any(windows, target_os = "macos"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--inspect-backup")) {
        let (Some(folder), Some(output), None) = (args.next(), args.next(), args.next()) else {
            return Err(eframe::Error::AppCreation(
                "用法 --inspect-backup 备份目录 新报告.json".into(),
            ));
        };
        return profile::inspect(std::path::Path::new(&folder), std::path::Path::new(&output))
            .map_err(eframe::Error::AppCreation);
    }
    let root = scene_studio::profile_root()
        .map_err(|e| eframe::Error::AppCreation(e.to_string().into()))?;
    if let Some(action @ ("--backup-profile" | "--verify-backup" | "--restore-profile")) =
        first.as_deref().and_then(std::ffi::OsStr::to_str)
    {
        let path = args
            .next()
            .filter(|p| !p.is_empty() && args.next().is_none())
            .ok_or_else(|| eframe::Error::AppCreation("请指定一个资料备份目录".into()))?;
        return profile::run(action, &root, std::path::Path::new(&path))
            .map_err(eframe::Error::AppCreation);
    }
    #[cfg(any(windows, target_os = "macos"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--profile-manager")) {
        if args
            .next()
            .is_some_and(|s| s != "--opengl" || args.next().is_some())
        {
            return Err(eframe::Error::AppCreation(
                "usage: orange-streaming --profile-manager [--opengl]".into(),
            ));
        }
        return profile::manager::open(root);
    }
    let _profile = match orange_sessions::profile::access(&root, false) {
        Ok(lock) => lock,
        #[cfg(any(windows, target_os = "macos"))]
        Err(_) if orange_sessions::profile::interrupted(&root).unwrap_or(false) => {
            return profile::manager::open(root);
        }
        Err(e) => return Err(eframe::Error::AppCreation(e)),
    };
    #[cfg(windows)]
    if first.as_deref() != Some(std::ffi::OsStr::new("--scene-studio")) {
        return open_rooms();
    }
    scene_studio::open()
}

#[cfg(windows)]
fn open_rooms() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: renderer(),
        viewport: egui::ViewportBuilder::default()
            .with_title("Orange Streaming · 通用直播工作台")
            .with_inner_size([1000.0, 640.0])
            .with_min_inner_size([720.0, 510.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Orange Streaming",
        options,
        Box::new(|cc| Ok(Box::new(studio::Studio::open(cc)?))),
    )
}
