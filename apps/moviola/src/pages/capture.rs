use std::path::PathBuf;

use egui::Ui;
use moviola_core::{
    games::{self, Evidence, Game, GameRules, Installed, KnownPrograms},
    settings::Capture,
};
use moviola_windows::{desktop, evidence::{Computer, known_by_windows}};

use crate::{
    app::Shared,
    theme::icon,
    widgets::{self, Tone, group, row},
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Games,
    Screen,
    App,
}

/// What is looked up when the page opens, not in every frame.
pub struct CapturePage {
    installed: Vec<Installed>,
    /// Programs with a window: name and executable.
    open: Vec<Game>,
}

impl CapturePage {
    pub fn new() -> Self {
        let computer = Computer::scan();
        // Stores also install tools and launchers.
        let tools = ["redistributable", "launcher", "gamesave", "crosshair", "wallpaper engine", "proton", "steamvr", "runtime"];
        let mut installed: Vec<Installed> =
            computer.installed().iter().filter(|g| !tools.iter().any(|t| g.name.to_lowercase().contains(t))).cloned().collect();
        let bundled = KnownPrograms::bundled();
        for exe in known_by_windows().into_iter().filter(|e| e.exists()) {
            if let Some(name) = games::recognise(&exe, &GameRules::default(), &bundled, &computer)
                && !installed.iter().any(|g| g.name == name)
            {
                installed.push(Installed { name, folder: exe });
            }
        }
        installed.sort_by_key(|g| g.name.to_lowercase());
        let mut open: Vec<Game> = Vec::new();
        for window in desktop::windows() {
            let file = window.exe.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            let ours = file.starts_with("moviola") || (file == "explorer.exe") || window.title.is_empty();
            if !ours && !open.iter().any(|g| games::same_path(&g.exe, &window.exe)) {
                open.push(Game { name: games::display_name(&window.exe, &computer), exe: window.exe });
            }
        }
        Self { installed, open }
    }

    pub fn show(&mut self, ui: &mut Ui, shared: &mut Shared) {
        widgets::title(ui, "Captura", "Qué vigila Moviola para poder guardar lo que acaba de pasar");
        ui.add_space(10.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(780.0);
            let mut mode = match &shared.settings.capture {
                Capture::Games => Mode::Games,
                Capture::Screen { .. } => Mode::Screen,
                Capture::App { .. } => Mode::App,
            };
            let options = [(Mode::Games, "Mis juegos".into()), (Mode::Screen, "Una pantalla".into()), (Mode::App, "Un programa".into())];
            if widgets::segmented(ui, &mut mode, &options) {
                let first = self.open.first().map(|g| g.exe.clone()).unwrap_or_default();
                shared.settings.capture = match mode {
                    Mode::Games => Capture::Games,
                    Mode::Screen => Capture::Screen { monitor: None },
                    Mode::App => Capture::App { exe: first },
                };
            }
            ui.add_space(6.0);
            match mode {
                Mode::Games => self.games(ui, shared),
                Mode::Screen => screens(ui, shared),
                Mode::App => self.apps(ui, shared),
            }
            ui.add_space(30.0);
        });
    }

    fn games(&self, ui: &mut Ui, shared: &mut Shared) {
        ui.label(
            egui::RichText::new("Empieza sola cuando abres un juego y graba solo su imagen y su sonido, aunque cambies a otra ventana.")
                .color(crate::theme::WEAK),
        );
        let mut change = None;
        let rules = shared.settings.games.clone();
        let is_in = |list: &[Game], exe: &PathBuf| list.iter().any(|g| games::same_path(&g.exe, exe));

        if !rules.added.is_empty() {
            group(ui, "Añadidos por ti", |ui| {
                for game in &rules.added {
                    row(ui, &game.name, &game.exe.display().to_string(), |ui| {
                        if widgets::button(ui, None, "Quitar", Tone::Quiet).clicked() {
                            change = Some(Change::Forget(game.clone()));
                        }
                    });
                }
            });
        }

        let candidates: Vec<&Game> =
            shared.status.recent.iter().filter(|g| !is_in(&rules.added, &g.exe) && !is_in(&rules.ignored, &g.exe)).take(8).collect();
        group(ui, "¿Falta alguno? Programas que has usado hace poco", |ui| {
            if candidates.is_empty() {
                row(ui, "Nada por ahora", "Abre el juego que falta y vuelve aquí, o búscalo en el disco.", |_| {});
            }
            for app in candidates {
                row(ui, &app.name, &app.exe.display().to_string(), |ui| {
                    if widgets::button(ui, None, "Es un juego", Tone::Quiet).clicked() {
                        change = Some(Change::Add(app.clone()));
                    }
                });
            }
            row(ui, "Buscar en el disco", "Elige el .exe del juego.", |ui| {
                if widgets::button(ui, Some(icon::ADD), "Añadir juego", Tone::Quiet).clicked()
                    && let Some(exe) = rfd::FileDialog::new().add_filter("Programa", &["exe"]).pick_file()
                {
                    change = Some(Change::Add(Game { name: games::display_name(&exe, &Computer::default()), exe }));
                }
            });
        });

        // The current one can be a mistake.
        let current = shared.status.target.clone();
        if let Some(name) = &current
            && let Some(game) = self.open.iter().find(|g| &g.name == name)
            && !is_in(&rules.added, &game.exe)
        {
            group(ui, "Ahora mismo", |ui| {
                row(ui, name, "Si no es un juego, Moviola no volverá a capturarlo.", |ui| {
                    if widgets::button(ui, None, "No es un juego", Tone::Quiet).clicked() {
                        change = Some(Change::Ignore(game.clone()));
                    }
                });
            });
        }

        if !rules.ignored.is_empty() {
            group(ui, "Nunca se capturan", |ui| {
                for game in &rules.ignored {
                    row(ui, &game.name, &game.exe.display().to_string(), |ui| {
                        if widgets::button(ui, None, "Quitar", Tone::Quiet).clicked() {
                            change = Some(Change::Forget(game.clone()));
                        }
                    });
                }
            });
        }

        group(ui, "Encontrados en tu ordenador", |ui| {
            for game in &self.installed {
                row(ui, &game.name, &game.folder.display().to_string(), |_| {});
            }
            row(ui, "Y cualquier otro que Moviola reconozca al abrirlo", "Los de Unity, Unreal, Godot, Steam, Epic, GOG, Xbox…", |_| {});
        });

        let rules = &mut shared.settings.games;
        let mut forget = |exe: &PathBuf| {
            rules.added.retain(|g| !games::same_path(&g.exe, exe));
            rules.ignored.retain(|g| !games::same_path(&g.exe, exe));
        };
        match change {
            Some(Change::Forget(game)) => forget(&game.exe),
            Some(Change::Add(game)) => {
                forget(&game.exe);
                rules.added.push(game);
            }
            Some(Change::Ignore(game)) => {
                forget(&game.exe);
                rules.ignored.push(game);
            }
            None => {}
        }
    }

    fn apps(&self, ui: &mut Ui, shared: &mut Shared) {
        let Capture::App { exe } = &mut shared.settings.capture else { return };
        group(ui, "Programa", |ui| {
            for app in &self.open {
                let selected = games::same_path(&app.exe, exe);
                row(ui, &app.name, &app.exe.display().to_string(), |ui| {
                    if widgets::chip(ui, if selected { "Elegido" } else { "Elegir" }, selected).clicked() {
                        *exe = app.exe.clone();
                    }
                });
            }
            if !self.open.iter().any(|g| games::same_path(&g.exe, exe)) {
                row(ui, "Elegido, pero cerrado", &exe.display().to_string(), |_| {});
            }
        });
    }
}

enum Change {
    Add(Game),
    Ignore(Game),
    Forget(Game),
}

fn screens(ui: &mut Ui, shared: &mut Shared) {
    let Capture::Screen { monitor } = &mut shared.settings.capture else { return };
    group(ui, "Pantalla", |ui| {
        for (index, found) in shared.monitors.iter().enumerate() {
            let selected = monitor.as_ref().map_or(index == 0, |m| *m == found.key);
            let (width, height) = found.area.size();
            let detail = if found.primary { format!("{width} × {height} · Principal") } else { format!("{width} × {height}") };
            row(ui, &format!("Pantalla {}", index + 1), &detail, |ui| {
                if widgets::chip(ui, if selected { "Elegida" } else { "Elegir" }, selected).clicked() {
                    *monitor = Some(found.key.clone());
                }
            });
        }
    });
    widgets::warning(ui, "En este modo Moviola captura siempre todo lo que se vea en la pantalla, y sus teclas están activas todo el tiempo.");
}
