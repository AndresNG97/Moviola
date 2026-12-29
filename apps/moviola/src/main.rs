//! The window: clips, editor and settings. It can be closed at any time, the engine goes on by itself.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod chrome;
mod jobs;
mod pages;
mod previews;
#[cfg(test)]
mod tests;
mod text;
mod theme;
mod widgets;

use moviola_windows::{desktop, process};
use pages::Page;

pub const TITLE: &str = "Moviola";

fn main() -> eframe::Result {
    let Some(_only_one) = process::claim_single_instance("MoviolaWindowInstance") else {
        desktop::bring_to_front(TITLE);
        return Ok(());
    };
    let icon = image::load_from_memory(include_bytes!("../../../assets/moviola.png")).expect("icon").into_rgba8();
    let viewport = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size([1180.0, 780.0])
        .with_min_inner_size([900.0, 620.0])
        .with_decorations(false)
        .with_icon(egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() });
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    // `moviola capture`, `moviola settings`: opens on that page.
    let page = std::env::args().nth(1).and_then(|name| Page::from_name(&name)).unwrap_or(Page::Clips);
    eframe::run_native(TITLE, options, Box::new(move |context| Ok(Box::new(app::App::new(&context.egui_ctx, page)))))
}
