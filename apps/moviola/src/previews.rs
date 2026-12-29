//! Pictures and facts about each clip, read in the background; pages just ask for them every frame.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
};

use anyhow::Result;
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use moviola_core::library::{self, Clip, ClipInfo};
use moviola_windows::{session::save_thumbnail, transcode};

const WORKERS: usize = 3;
const WIDTH: u32 = 640;
/// Beyond this many, those that have not been on screen lately are dropped.
const KEEP: usize = 200;

#[derive(Clone, Default)]
pub struct Preview {
    pub image: Option<TextureHandle>,
    pub info: Option<ClipInfo>,
}

type Key = (PathBuf, std::time::SystemTime);

pub struct Previews {
    known: HashMap<Key, (Preview, u64)>,
    requests: mpsc::Sender<Key>,
    results: mpsc::Receiver<(Key, Option<ColorImage>, Option<ClipInfo>)>,
    context: Context,
}

impl Previews {
    pub fn new(context: &Context, home: &Path) -> Self {
        let (requests, pending) = mpsc::channel::<Key>();
        let (finished, results) = mpsc::channel();
        let pending = Arc::new(Mutex::new(pending));
        for _ in 0..WORKERS {
            let (pending, finished, context, home) = (pending.clone(), finished.clone(), context.clone(), home.to_owned());
            thread::spawn(move || {
                loop {
                    let next = pending.lock().unwrap().recv();
                    let Ok(key) = next else { return };
                    let image = picture(&home, &key.0).ok();
                    let info = ClipInfo::read(&key.0).ok();
                    if finished.send((key, image, info)).is_err() {
                        return;
                    }
                    context.request_repaint();
                }
            });
        }
        Self { known: HashMap::new(), requests, results, context: context.clone() }
    }

    pub fn collect(&mut self) {
        let frame = self.context.cumulative_frame_nr();
        for (key, image, info) in self.results.try_iter() {
            let image = image.map(|i| self.context.load_texture("preview", i, TextureOptions::LINEAR));
            self.known.insert(key, (Preview { image, info }, frame));
        }
        if self.known.len() > KEEP {
            self.known.retain(|_, (_, seen)| frame - *seen < 600);
        }
    }

    pub fn get(&mut self, clip: &Clip) -> Preview {
        let key = (clip.path.clone(), clip.modified);
        let frame = self.context.cumulative_frame_nr();
        if let Some((preview, seen)) = self.known.get_mut(&key) {
            *seen = frame;
            return preview.clone();
        }
        let _ = self.requests.send(key.clone());
        self.known.insert(key, (Preview::default(), frame));
        Preview::default()
    }
}

/// The engine leaves a picture with each clip. The rest get theirs the first time they are seen.
fn picture(home: &Path, clip: &Path) -> Result<ColorImage> {
    let file = library::thumbnail(home, clip);
    let image = match std::fs::read(&file).map(|bytes| image::load_from_memory(&bytes)) {
        Ok(Ok(image)) => image.into_rgb8(),
        _ => {
            let middle = ClipInfo::read(clip)?.seconds / 2.0;
            let mut found = None;
            transcode::pictures(clip, &[middle], WIDTH, |image| {
                found = Some(image);
                false
            })?;
            let image = found.ok_or_else(|| anyhow::anyhow!("no picture"))?;
            let _ = save_thumbnail(&image, &file);
            image
        }
    };
    Ok(to_color_image(&image))
}

pub fn to_color_image(image: &image::RgbImage) -> ColorImage {
    ColorImage::from_rgb([image.width() as usize, image.height() as usize], image)
}
