#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod characters;
mod dialogue;
mod history;
mod microphone;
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
