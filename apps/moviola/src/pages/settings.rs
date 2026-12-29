use egui::Ui;
use moviola_core::{
    media::Codec,
    settings::{BITRATES, ClipKey, FRAME_RATES, HEIGHTS, Hotkey, LENGTHS, LONGEST, Preset, Sound, length_label},
};
use moviola_windows::{encoder, engine_link::{self, Command}, keyboard, paths, sound, system, transcode};

use crate::{
    app::Shared,
    text,
    theme::icon,
    widgets::{self, Tone, group, row},
};

pub struct SettingsPage {
    microphones: Vec<(String, String)>,
    codecs: Vec<Codec>,
    /// Codecs that this Windows cannot play.
    unplayable: Vec<Codec>,
    asking: Option<KeySlot>,
    /// The key that was already down when the question was asked does not count.
    released: bool,
    custom_length: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum KeySlot {
    Clip(usize),
    Record,
}

impl SettingsPage {
    pub fn new() -> Self {
        Self {
            microphones: sound::microphones(),
            codecs: Codec::ALL.into_iter().filter(|c| encoder::is_available(*c)).collect(),
            unplayable: Codec::ALL.into_iter().filter(|c| !transcode::can_play(*c)).collect(),
            asking: None,
            released: false,
            custom_length: false,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, shared: &mut Shared) {
        self.listen(ui, shared);
        widgets::title(ui, "Ajustes", "Los cambios se aplican al momento");
        ui.add_space(10.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(780.0);
            self.clips(ui, shared);
            self.quality(ui, shared);
            self.sound(ui, shared);
            general(ui, shared);
            ui.add_space(30.0);
        });
    }

    fn clips(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let mut remove = None;
        group(ui, "Clips", |ui| {
            for index in 0..shared.settings.clips.len() {
                let clip = shared.settings.clips[index];
                let name = if index == 0 { "Clip principal" } else { "Otro clip" };
                let detail = if index == 0 { "Guarda lo que acaba de pasar." } else { "La misma jugada, con otra duración." };
                row(ui, name, detail, |ui| {
                    if index > 0 && widgets::icon_button(ui, icon::DELETE, "Quitar").clicked() {
                        remove = Some(index);
                    }
                    self.key(ui, KeySlot::Clip(index), clip.key);
                    let mut seconds = clip.seconds;
                    let mut options: Vec<(u32, String)> = LENGTHS.iter().map(|s| (*s, length_label(*s))).collect();
                    if !LENGTHS.contains(&seconds) {
                        options.push((seconds, length_label(seconds)));
                    }
                    widgets::dropdown(ui, &format!("length {index}"), &mut seconds, &options);
                    shared.settings.clips[index].seconds = seconds;
                });
            }
            row(ui, "Duración a tu gusto", "Para el clip principal, hasta una hora.", |ui| {
                widgets::toggle(ui, &mut self.custom_length);
                if self.custom_length {
                    let seconds = &mut shared.settings.clips[0].seconds;
                    let (mut minutes, mut rest) = (*seconds / 60, *seconds % 60);
                    ui.add(egui::DragValue::new(&mut rest).range(0..=59).suffix(" s"));
                    ui.add(egui::DragValue::new(&mut minutes).range(0..=LONGEST / 60).suffix(" min"));
                    *seconds = (minutes * 60 + rest).clamp(1, LONGEST);
                }
            });
            row(ui, "Añadir otra duración", "Cada una con su tecla.", |ui| {
                if widgets::button(ui, Some(icon::ADD), "Añadir", Tone::Quiet).clicked() {
                    shared.settings.clips.push(ClipKey { seconds: 60, key: None });
                }
            });
            row(ui, "Grabar sin límite", "Una pulsación empieza y otra termina.", |ui| {
                self.key(ui, KeySlot::Record, shared.settings.record_key);
            });
        });
        if let Some(index) = remove {
            shared.settings.clips.remove(index);
        }
    }

    fn quality(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let native = shared.native_size();
        let longest = shared.settings.buffer_seconds();
        let quality = &mut shared.settings.quality;
        group(ui, "Calidad", |ui| {
            let mut preset = quality.preset(native);
            let summary = format!("Un clip de 30 s ocupará como mucho unos {}.", text::size(quality.clip_size(30)));
            row(ui, "Preajuste", &summary, |ui| {
                let options = [(Preset::Light, "Ligera"), (Preset::Medium, "720p"), (Preset::High, "1080p"), (Preset::Original, "Original")]
                    .map(|(p, name)| (Some(p), name.to_owned()));
                if widgets::segmented(ui, &mut preset, &options)
                    && let Some(preset) = preset
                {
                    *quality = preset.quality(quality.codec, native);
                }
            });
            let before = *quality;
            row(ui, "Resolución", "Nunca se agranda la imagen del juego.", |ui| {
                let name = |h: Option<u32>| h.map_or(format!("Original ({}p)", native.1), |h| format!("{h}p"));
                widgets::dropdown(ui, "height", &mut quality.height, &HEIGHTS.map(|h| (h, name(h))));
            });
            row(ui, "FPS", "", |ui| {
                widgets::segmented(ui, &mut quality.fps, &FRAME_RATES.map(|f| (f, f.to_string())));
            });
            if self.codecs.len() > 1 {
                row(ui, "Códec", "H.264 se ve en todas partes. Los otros ocupan menos.", |ui| {
                    let options: Vec<_> = self.codecs.iter().map(|c| (*c, c.label().to_owned())).collect();
                    widgets::segmented(ui, &mut quality.codec, &options);
                });
            }
            if *quality != before {
                quality.bitrate_mbps = quality.recommended_bitrate(native);
            }
            let advice = format!("Recomendado: {} Mbps. Más se ve mejor y ocupa más.", quality.recommended_bitrate(native));
            row(ui, "Bitrate", &advice, |ui| {
                ui.add(egui::DragValue::new(&mut quality.bitrate_mbps).range(BITRATES).suffix(" Mbps"));
                // Low values need finer steps than high ones.
                let mut position = (quality.bitrate_mbps as f32).ln();
                if widgets::slider(ui, &mut position, 0.0..=(*BITRATES.end() as f32).ln(), 180.0) {
                    quality.bitrate_mbps = position.exp().round() as u32;
                }
            });
            if self.unplayable.contains(&quality.codec) {
                let text = format!(
                    "Tu Windows no trae decodificador de {}: los clips se graban y se recortan bien, pero para verlos o comprimirlos hará falta otro programa, como VLC.",
                    quality.codec.label()
                );
                widgets::warning(ui, &text);
            }
        });
        let bytes = quality.clip_size(longest);
        let memory = shared.settings.memory_mb as u64 * 1_000_000;
        group(ui, "Memoria", |ui| {
            let detail = match bytes > memory {
                true => format!("Recordar {} ocupa hasta {}: lo que no quepa irá al disco.", length_label(longest), text::size(bytes)),
                false => format!("Recordar {} ocupa hasta {}. No se toca el disco.", length_label(longest), text::size(bytes)),
            };
            row(ui, "Memoria para el búfer", &detail, |ui| {
                let options = [256u32, 512, 1024, 2048].map(|m| (m, if m < 1000 { format!("{m} MB") } else { format!("{} GB", m / 1024) }));
                widgets::segmented(ui, &mut shared.settings.memory_mb, &options);
            });
        });
    }

    fn sound(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let audio = &mut shared.settings.audio;
        group(ui, "Sonido", |ui| {
            row(ui, "Qué se oye", "Solo el juego deja fuera la música y las llamadas.", |ui| {
                let options = [(Sound::Captured, "Solo el juego".into()), (Sound::Everything, "Todo".into()), (Sound::Nothing, "Nada".into())];
                widgets::segmented(ui, &mut audio.sound, &options);
            });
            if audio.sound != Sound::Nothing {
                volume(ui, "Volumen", &mut audio.volume);
            }
            row(ui, "Micrófono", "Tu voz, mezclada con el juego.", |ui| {
                widgets::toggle(ui, &mut audio.microphone);
            });
            if audio.microphone {
                row(ui, "Cuál", "", |ui| {
                    let mut options = vec![(None, "El de Windows".to_owned())];
                    options.extend(self.microphones.iter().map(|(id, name)| (Some(id.clone()), name.clone())));
                    widgets::dropdown(ui, "microphone", &mut audio.microphone_device, &options);
                });
                volume(ui, "Volumen del micrófono", &mut audio.microphone_volume);
            }
        });
    }

    fn key(&mut self, ui: &mut Ui, slot: KeySlot, key: Option<Hotkey>) {
        let waiting = self.asking == Some(slot);
        let label = match key {
            _ if waiting => "Pulsa una tecla…".into(),
            Some(key) => key.label(),
            None => "Elegir tecla".into(),
        };
        if widgets::chip(ui, &label, waiting).clicked() {
            self.asking = if waiting { None } else { Some(slot) };
            self.released = false;
            // Otherwise the current key would save a clip instead of arriving here.
            engine_link::send(Command::HoldKeys(self.asking.is_some()));
        }
    }

    fn listen(&mut self, ui: &Ui, shared: &mut Shared) {
        let Some(slot) = self.asking else { return };
        let focused = ui.input(|i| i.viewport().focused.unwrap_or(true));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        let choice = keyboard::choice();
        self.released |= choice.is_none();
        let done = match choice.filter(|_| self.released) {
            _ if !focused => true,
            Some(keyboard::Choice::Key(key)) => {
                // A key cannot do two things.
                let clips = &mut shared.settings.clips;
                clips.iter_mut().filter(|c| c.key == Some(key)).for_each(|c| c.key = None);
                shared.settings.record_key.take_if(|k| *k == key);
                match slot {
                    KeySlot::Clip(index) => _ = shared.settings.clips.get_mut(index).map(|c| c.key = Some(key)),
                    KeySlot::Record => shared.settings.record_key = Some(key),
                }
                true
            }
            Some(keyboard::Choice::NeedsModifier) => {
                shared.fail(&anyhow::anyhow!("Las letras y los números necesitan Ctrl o Alt, para que puedas seguir escribiendo"));
                self.released = false;
                false
            }
            Some(keyboard::Choice::Cancel) => true,
            None => false,
        };
        if done {
            self.stop_asking();
        }
    }

    pub fn stop_asking(&mut self) {
        if self.asking.take().is_some() {
            engine_link::send(Command::HoldKeys(false));
        }
    }
}

fn volume(ui: &mut Ui, name: &str, value: &mut f32) {
    row(ui, name, "", |ui| {
        ui.label(format!("{:.0} %", *value * 100.0));
        widgets::slider(ui, value, 0.0..=2.0, 180.0);
    });
}

fn general(ui: &mut Ui, shared: &mut Shared) {
    group(ui, "Avisos", |ui| {
        row(ui, "Tarjeta al guardar", "Aparece un momento sobre el juego y nunca sale en el clip.", |ui| {
            widgets::toggle(ui, &mut shared.settings.show_notice);
        });
        row(ui, "Sonido al guardar", "Tampoco sale en el clip.", |ui| {
            widgets::toggle(ui, &mut shared.settings.play_sound);
        });
        row(ui, "Cursor del ratón", "Se ve en los clips.", |ui| {
            widgets::toggle(ui, &mut shared.settings.show_cursor);
        });
    });
    group(ui, "General", |ui| {
        row(ui, "Empezar con Windows", "Solo el motor, sin abrir esta ventana.", |ui| {
            let mut on = shared.autostart;
            if widgets::toggle(ui, &mut on).changed() {
                shared.set_autostart(on);
            }
        });
        let folder = paths::clips(&shared.settings);
        row(ui, "Carpeta de los clips", &folder.display().to_string(), |ui| {
            if widgets::button(ui, None, "Cambiar", Tone::Quiet).clicked()
                && let Some(chosen) = rfd::FileDialog::new().set_directory(&folder).pick_folder()
            {
                shared.settings.folder = Some(chosen);
            }
            if widgets::button(ui, Some(icon::FOLDER), "Abrir", Tone::Quiet).clicked() {
                let _ = std::fs::create_dir_all(&folder);
                system::open(&folder);
            }
        });
    });
}
