#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod characters;
#[cfg(windows)]
mod dialogue;
#[cfg(windows)]
mod history;
#[cfg(windows)]
mod listening;
#[cfg(windows)]
mod microphone;
#[cfg(windows)]
mod presenter;
#[cfg(windows)]
mod programme;
#[cfg(windows)]
mod relay;
#[cfg(windows)]
mod room;
#[cfg(windows)]
mod secrets;
#[cfg(windows)]
mod speech;
#[cfg(windows)]
mod studio;
#[cfg(windows)]
mod team;
#[cfg(windows)]
mod viewing;

#[cfg(not(windows))]
mod relay {
    pub(crate) mod scenes;
}
#[cfg(target_os = "macos")]
mod history {
    pub(crate) mod calibration;
}
mod production;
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

fn run_app() -> eframe::Result {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some(std::ffi::OsStr::new("--check-audio")) {
        let path = args
            .next()
            .filter(|_| args.next().is_none())
            .ok_or_else(|| {
                eframe::Error::AppCreation(
                    "usage: orange-streaming --check-audio NEW_REPORT.json".into(),
                )
            })?;
        return production::worker::audio_check::run(std::path::Path::new(&path));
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
    #[cfg(windows)]
    if first.as_deref() != Some(std::ffi::OsStr::new("--scene-studio")) {
        return open_rooms();
    }
    scene_studio::open()
}

#[cfg(windows)]
fn open_rooms() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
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
