//! Drives the real app without a window. These use the graphics card, so they only run on request, with
//! `MOVIOLA_HOME` pointing at a disposable folder that has some clips:
//! `cargo test --profile quick -p moviola -- --ignored`. Pictures go to `MOVIOLA_HOME/shots`.

use std::{
    cell::RefCell,
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::Harness;
use moviola_windows::{desktop, paths};

use crate::{app::App, pages::Page};

struct Robot {
    harness: Harness<'static>,
    app: Rc<RefCell<Option<App>>>,
}

impl Robot {
    fn open(page: Page) -> Self {
        assert!(std::env::var_os("MOVIOLA_HOME").is_some(), "never on the user's own clips");
        desktop::use_real_pixels();
        let app: Rc<RefCell<Option<App>>> = Rc::default();
        let shown = app.clone();
        let harness = Harness::builder().with_size(vec2(1180.0, 780.0)).wgpu().build_ui(move |ui| {
            let mut slot = shown.borrow_mut();
            // Fonts set during a pass exist from the next one on.
            match slot.as_mut() {
                Some(app) => app.draw(ui),
                None => *slot = Some(App::new(ui.ctx(), page)),
            }
        });
        let mut robot = Self { harness, app };
        robot.wait(1.2);
        robot
    }

    fn wait(&mut self, seconds: f32) {
        let start = Instant::now();
        while start.elapsed().as_secs_f32() < seconds {
            self.harness.step();
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn until(&mut self, limit: u64, what: &str, done: impl Fn(&App) -> bool) {
        let start = Instant::now();
        while !self.look(&done) {
            assert!(start.elapsed().as_secs() < limit, "{what} never happened; notice: {:?}", self.look(|a| a.shared.notice_text().map(str::to_owned)));
            self.wait(0.05);
        }
    }

    fn look<T>(&self, question: impl FnOnce(&App) -> T) -> T {
        question(self.app.borrow().as_ref().unwrap())
    }

    fn button(&mut self, at: Pos2, button: PointerButton, pressed: bool) {
        self.harness.event(Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
        self.harness.step();
    }

    fn click(&mut self, x: f32, y: f32) {
        let at = pos2(x, y);
        self.harness.event(Event::PointerMoved(at));
        self.wait(0.1);
        self.button(at, PointerButton::Primary, true);
        self.button(at, PointerButton::Primary, false);
        self.wait(0.2);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.harness.event(Event::PointerMoved(from));
        self.wait(0.05);
        self.button(from, PointerButton::Primary, true);
        for step in 1..=8 {
            self.harness.event(Event::PointerMoved(from + (to - from) * step as f32 / 8.0));
            self.wait(0.04);
        }
        self.button(to, PointerButton::Primary, false);
        self.wait(0.4);
    }

    fn shot(&mut self, name: &str) {
        let folder = paths::home().join("shots");
        std::fs::create_dir_all(&folder).unwrap();
        let picture = self.harness.render().unwrap();
        image::RgbaImage::from_raw(picture.width(), picture.height(), picture.into_raw()).unwrap().save(folder.join(format!("{name}.png"))).unwrap();
    }
}

#[test]
#[ignore = "graphics card"]
fn edit_a_clip() {
    let mut robot = Robot::open(Page::Clips);
    robot.shot("clips");
    let count = robot.look(|a| a.shared.clips.len());
    robot.click(690.0, 320.0);
    robot.until(5, "the editor", |a| a.editor.is_some());
    robot.wait(1.5);
    robot.harness.key_press(Key::Space);
    robot.wait(0.4);
    robot.shot("editor-1");
    // The strip goes from 252 to 1128; its handles are just outside.
    robot.drag(pos2(246.0, 630.0), pos2(500.0, 630.0));
    robot.drag(pos2(1135.0, 630.0), pos2(900.0, 630.0));
    robot.shot("editor-2-cut");
    let (from, to) = robot.look(|a| a.editor.as_ref().map(|e| (e.selection().from, e.selection().to)).unwrap());
    assert!(from > 0.0 && from * 2.0 % 1.0 < 0.05 && to > from, "{from} {to}");
    robot.app.borrow_mut().as_mut().map(|a| a.shared.work(crate::jobs::Work::Save(a.editor.as_ref().unwrap().selection())));
    robot.until(10, "the cut", |a| a.shared.notice_text().is_some_and(|t| t.contains("guardado")));
    robot.shot("editor-3-saved");
    robot.harness.key_press(Key::Escape);
    robot.wait(0.3);
    assert!(robot.look(|a| a.editor.is_none()));
    assert_eq!(robot.look(|a| a.shared.clips.len()), count + 1);
}

#[test]
#[ignore = "graphics card"]
fn other_pages() {
    for (page, name) in [(Page::Capture, "capture"), (Page::Settings, "settings")] {
        let mut robot = Robot::open(page);
        robot.shot(name);
        robot.harness.event(Event::PointerMoved(pos2(600.0, 500.0)));
        robot.harness.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -640.0), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel });
        robot.wait(0.6);
        robot.shot(&format!("{name}-2"));
    }
}

/// The picture of the README. It describes no real computer: `MOVIOLA_HOME` holds invented games.
#[test]
#[ignore = "pictures only"]
fn readme_picture() {
    let mut robot = Robot::open(Page::Clips);
    robot.app.borrow_mut().as_mut().unwrap().shared.autostart = true;
    robot.wait(2.5);
    // Notices could carry folders of this computer.
    assert_eq!(robot.look(|a| a.shared.notice_text().map(str::to_owned)), None);
    robot.shot("readme");
}
