//! Looks at a clip, cuts it and takes it elsewhere.

use std::sync::mpsc;

use egui::{Align2, Color32, ColorImage, CornerRadius, CursorIcon, Key, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2, vec2};
use moviola_core::{library::{Clip, ClipInfo}, mp4::Movie, shrink::SIZES_MB, trim};
use moviola_windows::{player::Player, system, transcode};

use crate::{
    app::Shared,
    jobs::{Selection, Work},
    previews::to_color_image,
    text,
    theme::{self, icon},
    widgets::{self, Tone},
};

const PREVIEW_WIDTH: u32 = 1280;
const STRIP_PICTURES: usize = 12;
const STRIP_HEIGHT: f32 = 56.0;
const HANDLE: f32 = 12.0;
const SHORTEST: f64 = 0.5;

pub struct Editor {
    pub clip: Clip,
    info: Option<ClipInfo>,
    /// Instants at which a cut can begin.
    starts: Vec<f64>,
    from: f64,
    to: f64,
    player: Option<Player>,
    problem: Option<String>,
    frame: Option<TextureHandle>,
    strip: Vec<TextureHandle>,
    strip_pictures: mpsc::Receiver<ColorImage>,
    started: bool,
    dragging: Option<Grip>,
    /// Where the playhead is asked to go, while the player is still busy with the last request.
    wanted: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Grip {
    From,
    To,
    Head,
}

impl Editor {
    pub fn open(clip: Clip, shared: &Shared) -> Self {
        let movie = Movie::open(&clip.path).ok();
        let info = ClipInfo::read(&clip.path).ok();
        let context = shared.context.clone();
        let wake = move || context.request_repaint();
        let (player, problem) = match Player::open(&clip.path, PREVIEW_WIDTH, wake) {
            Ok(player) => {
                player.set_volume(shared.settings.player_volume);
                (Some(player), None)
            }
            Err(error) => (None, Some(format!("{error:#}"))),
        };
        let seconds = info.map_or(0.0, |i| i.seconds);
        let (sender, strip_pictures) = mpsc::channel();
        let (path, context) = (clip.path.clone(), shared.context.clone());
        std::thread::spawn(move || {
            let times: Vec<f64> = (0..STRIP_PICTURES).map(|n| seconds * (n as f64 + 0.5) / STRIP_PICTURES as f64).collect();
            let _ = transcode::pictures(&path, &times, 200, |image| {
                context.request_repaint();
                sender.send(to_color_image(&image)).is_ok()
            });
        });
        Self {
            starts: movie.as_ref().map(trim::starts).unwrap_or_default(),
            to: seconds,
            from: 0.0,
            clip,
            info,
            player,
            problem,
            frame: None,
            strip: Vec::new(),
            strip_pictures,
            started: false,
            dragging: None,
            wanted: None,
        }
    }

    fn seconds(&self) -> f64 {
        self.info.map_or(0.0, |i| i.seconds)
    }

    fn time(&self) -> f64 {
        self.wanted.or(self.player.as_ref().map(Player::time)).unwrap_or(0.0).clamp(0.0, self.seconds())
    }

    fn go_to(&mut self, seconds: f64) {
        self.wanted = Some(seconds.clamp(0.0, self.seconds()));
    }

    fn toggle(&mut self) {
        let Some(player) = &self.player else { return };
        if player.is_playing() {
            return player.pause();
        }
        let time = self.time();
        if time < self.from - 0.05 || time >= self.to - 0.1 {
            player.seek(self.from);
            self.wanted = None;
        }
        player.play();
    }

    pub fn selection(&self) -> Selection {
        let whole = self.from < 0.01 && self.to > self.seconds() - 0.01;
        Selection { clip: self.clip.path.clone(), from: self.from, to: self.to, whole }
    }

    /// Returns false when the user is done with it.
    pub fn show(&mut self, ui: &mut Ui, shared: &mut Shared) -> bool {
        self.advance(ui);
        let mut stay = self.keys(ui, shared);
        ui.horizontal(|ui| {
            stay &= !widgets::icon_button(ui, icon::BACK, "Volver (Esc)").clicked();
            let detail = match &self.info {
                Some(info) => format!(
                    "{} · {} · {}{}",
                    text::moment(self.clip.modified),
                    text::size(self.clip.size),
                    text::resolution(info),
                    info.codec.map(|c| format!(" · {}", c.label())).unwrap_or_default()
                ),
                None => "No se puede leer este vídeo".into(),
            };
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add(egui::Label::new(egui::RichText::new(text::title(&self.clip)).font(theme::bold(17.0))).truncate());
                ui.label(egui::RichText::new(detail).font(theme::text(12.0)).color(theme::WEAK));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(18.0);
                if widgets::icon_button(ui, icon::DELETE, "Borrar").clicked() {
                    shared.deleting = Some(self.clip.clone());
                }
                if widgets::icon_button(ui, icon::FOLDER, "Mostrar en la carpeta").clicked() {
                    system::reveal(&self.clip.path);
                }
                if widgets::icon_button(ui, icon::EDIT, "Cambiar el nombre").clicked() {
                    shared.renaming = Some((self.clip.clone(), text::title(&self.clip).to_owned()));
                }
            });
        });
        ui.add_space(6.0);

        const BELOW: f32 = STRIP_HEIGHT + 150.0;
        let room = ui.available_rect_before_wrap();
        let screen = Rect::from_min_size(room.min, vec2(room.width() - 18.0, (room.height() - BELOW).max(120.0)));
        self.screen(ui, screen);
        ui.allocate_rect(screen, Sense::hover());
        ui.add_space(8.0);
        self.timeline(ui, screen.width());
        ui.add_space(4.0);
        self.controls(ui, shared);
        ui.add_space(6.0);
        self.actions(ui, shared);
        stay
    }

    /// Keeps player, picture and selection in step.
    fn advance(&mut self, ui: &Ui) {
        for image in self.strip_pictures.try_iter() {
            self.strip.push(ui.ctx().load_texture("strip", image, TextureOptions::LINEAR));
        }
        let Some(player) = &mut self.player else { return };
        if self.problem.is_none() {
            self.problem = player.problem();
        }
        if player.is_ready() && !self.started {
            self.started = true;
            player.play();
        }
        if let Some(time) = self.wanted
            && player.is_ready()
            && !player.is_seeking()
        {
            // One request at a time: the last one always arrives.
            if (player.time() - time).abs() > 0.001 {
                player.seek(time);
            } else if self.dragging.is_none() {
                self.wanted = None;
            }
        }
        if player.is_playing() && self.dragging.is_none() && self.wanted.is_none() && player.time() >= self.to {
            player.pause();
        }
        match player.picture() {
            Ok(Some((size, pixels))) => {
                let image = ColorImage::from_rgba_unmultiplied([size.0 as usize, size.1 as usize], pixels);
                match &mut self.frame {
                    Some(frame) => frame.set(image, TextureOptions::LINEAR),
                    None => self.frame = Some(ui.ctx().load_texture("frame", image, TextureOptions::LINEAR)),
                }
            }
            Ok(None) => {}
            Err(error) => self.problem = Some(format!("{error:#}")),
        }
        if player.is_playing() || self.wanted.is_some() {
            ui.ctx().request_repaint();
        }
    }

    fn keys(&mut self, ui: &Ui, shared: &mut Shared) -> bool {
        if shared.is_asking() {
            return true;
        }
        let pressed = |key: Key| ui.input(|i| i.key_pressed(key));
        if pressed(Key::Space) {
            self.toggle();
        }
        let step = if ui.input(|i| i.modifiers.shift) { 5.0 } else { 1.0 };
        if pressed(Key::ArrowLeft) {
            self.go_to(self.time() - step);
        }
        if pressed(Key::ArrowRight) {
            self.go_to(self.time() + step);
        }
        if pressed(Key::I) {
            self.set_from(self.time());
        }
        if pressed(Key::O) {
            self.set_to(self.time());
        }
        if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
            shared.work(Work::Copy(self.selection()));
        }
        !pressed(Key::Escape)
    }

    /// Only where a cut is possible without losing quality.
    fn set_from(&mut self, time: f64) {
        let limit = self.to - SHORTEST;
        let nearest = self.starts.iter().filter(|s| **s <= limit).min_by(|a, b| (*a - time).abs().total_cmp(&(*b - time).abs()));
        self.from = nearest.copied().unwrap_or(0.0);
    }

    fn set_to(&mut self, time: f64) {
        self.to = time.clamp((self.from + SHORTEST).min(self.seconds()), self.seconds());
    }

    fn screen(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().rect_filled(area, 14.0, Color32::BLACK);
        let response = ui.interact(area, ui.scope_id().with("screen"), Sense::click());
        if let Some(problem) = &self.problem {
            let text = format!("{problem}\nPuedes recortarlo y copiarlo igualmente, o abrirlo con otro programa.");
            ui.painter().text(area.center(), Align2::CENTER_CENTER, text, theme::text(14.0), theme::WEAK);
            return;
        }
        if let Some(frame) = &self.frame {
            let size = frame.resolution_vec2();
            let scale = (area.width() / size.x).min(area.height() / size.y);
            egui::Image::new(frame).corner_radius(CornerRadius::same(14)).paint_at(ui, Rect::from_center_size(area.center(), size * scale));
        }
        if response.clicked() {
            self.toggle();
        }
        let paused = self.player.as_ref().is_some_and(|p| p.is_ready() && !p.is_playing());
        if paused && self.dragging.is_none() {
            ui.painter().circle_filled(area.center(), 34.0, Color32::from_black_alpha(150));
            ui.painter().text(area.center() + vec2(2.0, 0.0), Align2::CENTER_CENTER, icon::PLAY, theme::icons(26.0), Color32::WHITE);
        }
    }

    fn timeline(&mut self, ui: &mut Ui, width: f32) {
        let seconds = self.seconds().max(0.001);
        let (area, response) = ui.allocate_exact_size(vec2(width, STRIP_HEIGHT), Sense::click_and_drag());
        let strip = area.shrink2(vec2(HANDLE, 0.0));
        let x_of = |time: f64| strip.left() + strip.width() * (time / seconds) as f32;
        let painter = ui.painter().with_clip_rect(area);
        painter.rect_filled(strip, 6.0, theme::SURFACE);
        let step = strip.width() / STRIP_PICTURES as f32;
        for (index, picture) in self.strip.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(strip.left() + step * index as f32, strip.top()), vec2(step + 0.5, STRIP_HEIGHT));
            widgets::paint_cover(ui, picture, cell, 0);
        }
        let (left, right) = (x_of(self.from), x_of(self.to));
        for out in [Rect::from_min_max(strip.min, pos2(left, strip.bottom())), Rect::from_min_max(pos2(right, strip.top()), strip.max)] {
            painter.rect_filled(out, 0.0, Color32::from_black_alpha(185));
        }
        let kept = Rect::from_min_max(pos2(left, strip.top()), pos2(right, strip.bottom()));
        painter.rect_stroke(kept, 0.0, Stroke::new(2.0, theme::ACCENT), StrokeKind::Inside);
        let before = Rect::from_min_max(pos2(left - HANDLE, strip.top()), pos2(left, strip.bottom()));
        let after = Rect::from_min_max(pos2(right, strip.top()), pos2(right + HANDLE, strip.bottom()));
        for (handle, radius) in [(before, CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }), (after, CornerRadius { ne: 6, se: 6, nw: 0, sw: 0 })] {
            painter.rect_filled(handle, radius, theme::ACCENT);
            let line = [handle.center() - vec2(0.0, 8.0), handle.center() + vec2(0.0, 8.0)];
            painter.line_segment(line, Stroke::new(2.0, theme::ON_ACCENT));
        }
        let head = x_of(self.time());
        painter.line_segment([pos2(head, strip.top()), pos2(head, strip.bottom())], Stroke::new(2.0, Color32::WHITE));

        let grip_at = |x: f32| match x {
            x if (before.left() - 4.0..=before.right() + 4.0).contains(&x) => Grip::From,
            x if (after.left() - 4.0..=after.right() + 4.0).contains(&x) => Grip::To,
            _ => Grip::Head,
        };
        if let Some(pointer) = response.hover_pos() {
            let over = self.dragging.unwrap_or_else(|| grip_at(pointer.x));
            ui.ctx().set_cursor_icon(if over == Grip::Head { CursorIcon::PointingHand } else { CursorIcon::ResizeHorizontal });
        }
        if response.is_pointer_button_down_on() && self.dragging.is_none() {
            self.dragging = ui.input(|i| i.pointer.press_origin()).map(|p| grip_at(p.x));
            if let Some(player) = &self.player {
                player.pause();
            }
        }
        if let (Some(grip), Some(pointer)) = (self.dragging, response.interact_pointer_pos()) {
            let time = ((pointer.x - strip.left()) / strip.width()) as f64 * seconds;
            match grip {
                Grip::From => {
                    self.set_from(time);
                    self.go_to(self.from);
                }
                Grip::To => {
                    self.set_to(time);
                    // The last picture that stays.
                    self.go_to(self.to - 0.02);
                }
                Grip::Head => self.go_to(time),
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.dragging = None;
        }
    }

    fn controls(&mut self, ui: &mut Ui, shared: &mut Shared) {
        ui.horizontal(|ui| {
            let playing = self.player.as_ref().is_some_and(Player::is_playing);
            let (glyph, hint) = if playing { (icon::PAUSE, "Pausar (espacio)") } else { (icon::PLAY, "Reproducir (espacio)") };
            if widgets::icon_button(ui, glyph, hint).clicked() {
                self.toggle();
            }
            ui.label(egui::RichText::new(format!("{} / {}", text::precise(self.time()), text::precise(self.seconds()))).color(theme::WEAK));
            ui.add_space(12.0);
            let volume = shared.settings.player_volume;
            let glyph = if volume == 0.0 { icon::MUTE } else { icon::VOLUME };
            let mut new = volume;
            if widgets::icon_button(ui, glyph, "Silenciar").clicked() {
                new = if volume == 0.0 { 0.8 } else { 0.0 };
            }
            widgets::slider(ui, &mut new, 0.0..=1.0, 110.0);
            if new != volume {
                shared.settings.player_volume = new;
                if let Some(player) = &self.player {
                    player.set_volume(new);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(18.0);
                let text = match self.selection().whole {
                    true => "Arrastra los extremos para recortar".into(),
                    false => format!("Te quedas con {} s", format!("{:.1}", self.to - self.from).replace('.', ",")),
                };
                ui.label(egui::RichText::new(text).color(theme::WEAK));
            });
        });
    }

    fn actions(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let mut work = None;
        ui.horizontal(|ui| {
            let selection = self.selection();
            ui.add_enabled_ui(!shared.is_working() && self.info.is_some(), |ui| {
                if widgets::button(ui, Some(icon::COPY), "Copiar", Tone::Primary).on_hover_text("Para pegarlo con Ctrl + V en Discord, WhatsApp…").clicked() {
                    work = Some(Work::Copy(selection.clone()));
                }
                ui.add_enabled_ui(!selection.whole, |ui| {
                    if widgets::button(ui, Some(icon::CUT), "Guardar recorte", Tone::Quiet).on_hover_text("Un clip nuevo, sin perder calidad").clicked() {
                        work = Some(Work::Save(selection.clone()));
                    }
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(18.0);
                ui.add_enabled_ui(!shared.is_working() && self.problem.is_none() && self.info.is_some(), |ui| {
                    ui.horizontal(|ui| {
                        for megabytes in SIZES_MB.iter().rev() {
                            let hint = if *megabytes == 10 { "El límite de Discord sin pagar" } else { "Comprime y copia" };
                            if widgets::chip(ui, &format!("{megabytes} MB"), false).on_hover_text(hint).clicked() {
                                work = Some(Work::CopySmall(selection.clone(), *megabytes));
                            }
                        }
                    });
                });
                ui.label(egui::RichText::new("Copiar comprimido").color(theme::WEAK));
            });
        });
        if let Some(work) = work {
            shared.work(work);
        }
    }
}
