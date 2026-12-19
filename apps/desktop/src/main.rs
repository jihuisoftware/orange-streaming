#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod characters;
mod dialogue;
mod history;
mod listening;
mod microphone;
mod presenter;
mod programme;
mod relay;
mod room;
mod secrets;
mod speech;
mod studio;
mod team;
mod viewing;

use eframe::egui;

fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--export-blender-kit")) {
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
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Orange Streaming · 虚拟角色直播工作室")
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
