use egui::Ui;
use moviola_core::library::Clip;
use moviola_windows::{paths, share, system};

use crate::{
    TITLE,
    app::Shared,
    jobs::{Selection, Work},
    text,
    theme::{self, icon},
    widgets::{self, Card, Tone},
};

pub fn show(ui: &mut Ui, shared: &mut Shared) {
    ui.horizontal(|ui| {
        let total: u64 = shared.clips.iter().map(|c| c.size).sum();
        let detail = match shared.clips.len() {
            0 => "Aquí aparecerán tus mejores momentos".into(),
            1 => format!("1 clip · {}", text::size(total)),
            count => format!("{count} clips · {}", text::size(total)),
        };
        widgets::title(ui, "Clips", &detail);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(18.0);
            if widgets::button(ui, Some(icon::FOLDER), "Abrir carpeta", Tone::Quiet).clicked() {
                let folder = paths::clips(&shared.settings);
                let _ = std::fs::create_dir_all(&folder);
                system::open(folder);
            }
        });
    });
    ui.add_space(8.0);
    if !shared.autostart {
        suggest_autostart(ui, shared);
    }
    if shared.clips.is_empty() {
        return welcome(ui, shared);
    }

    let mut games: Vec<String> = Vec::new();
    for clip in &shared.clips {
        if !games.contains(&clip.game) {
            games.push(clip.game.clone());
        }
    }
    if shared.filter.as_ref().is_some_and(|f| !games.contains(f)) {
        shared.filter = None;
    }
    if games.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            if widgets::chip(ui, "Todos", shared.filter.is_none()).clicked() {
                shared.filter = None;
            }
            for game in &games {
                let name = if game.is_empty() { "Sin juego" } else { game };
                if widgets::chip(ui, name, shared.filter.as_ref() == Some(game)).clicked() {
                    shared.filter = Some(game.clone());
                }
            }
        });
        ui.add_space(8.0);
    }

    let filter = shared.filter.clone();
    let clips: Vec<Clip> = shared.clips.iter().filter(|c| filter.as_ref().is_none_or(|f| *f == c.game)).cloned().collect();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        widgets::grid(ui, clips.len(), |ui, index, rect| {
            let clip = &clips[index];
            let preview = shared.previews.get(clip);
            let mut detail = format!("{} · {}", text::moment(clip.modified), text::size(clip.size));
            if let Some(info) = &preview.info {
                detail = format!("{detail} · {}", text::resolution(info));
            }
            let badge = preview.info.map(|i| text::duration(i.seconds));
            let card = Card { image: preview.image, title: text::title(clip), detail: &detail, badge: badge.as_deref() };
            let response = widgets::card(ui, rect, &clip.path, card);
            if response.clicked() {
                shared.open = Some(clip.clone());
            }
            if response.drag_started_by(egui::PointerButton::Primary)
                && let Err(error) = share::drag_file(TITLE, &clip.path)
            {
                shared.fail(&error);
            }
            response.context_menu(|ui| menu(ui, shared, clip));
        });
    });
}

fn menu(ui: &mut Ui, shared: &mut Shared, clip: &Clip) {
    ui.set_min_width(190.0);
    let whole = || Selection { clip: clip.path.clone(), from: 0.0, to: f64::MAX, whole: true };
    if ui.button("Copiar").clicked() {
        shared.work(Work::Copy(whole()));
    }
    if ui.button("Copiar en 10 MB (Discord)").clicked() {
        let to = shared.previews.get(clip).info.map_or(f64::MAX, |i| i.seconds);
        shared.work(Work::CopySmall(Selection { to, ..whole() }, 10));
    }
    if ui.button("Mostrar en la carpeta").clicked() {
        system::reveal(&clip.path);
    }
    ui.separator();
    if ui.button("Cambiar el nombre…").clicked() {
        shared.renaming = Some((clip.clone(), text::title(clip).to_owned()));
    }
    if ui.button(egui::RichText::new("Borrar…").color(theme::DANGER)).clicked() {
        shared.deleting = Some(clip.clone());
    }
}

fn suggest_autostart(ui: &mut Ui, shared: &mut Shared) {
    egui::Frame::new().fill(theme::SURFACE).corner_radius(12).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.set_height(36.0);
            ui.label("¿Quieres que Moviola esté siempre lista al encender el ordenador?");
            if widgets::button(ui, None, "Sí, activar", Tone::Quiet).clicked() {
                shared.set_autostart(true);
            }
        });
    });
    ui.add_space(8.0);
}

fn welcome(ui: &mut Ui, shared: &Shared) {
    let main = shared.settings.clips[0];
    let detail = match main.key {
        Some(key) => format!(
            "Abre un juego y pulsa {} después de una buena jugada: se guardan los últimos {}.",
            key.label(),
            moviola_core::settings::length_label(main.seconds)
        ),
        None => "Elige una tecla en Ajustes para guardar tus jugadas.".into(),
    };
    widgets::empty(ui, icon::CLIPS, "Todavía no hay clips", &detail);
}
