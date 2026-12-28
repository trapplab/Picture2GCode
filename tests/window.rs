use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use eframe::{
    App as _, Storage,
    egui::{
        Event, Key, Modifiers, PointerButton, Pos2, TouchDeviceId, TouchId, TouchPhase, Vec2,
        accesskit::Role,
    },
};
use egui_kittest::{Harness, kittest::Queryable};
use picture2gcode::app::App;

/// Workers answer from another thread, so wait until `text` appears.
fn wait_for(harness: &mut Harness<'_, App>, text: &str) {
    for _ in 0..500 {
        harness.step();
        if harness.query_by_label_contains(text).is_some() {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("`{text}` did not appear");
}

fn window(picture: &Path) -> Harness<'static, App> {
    let mut harness = Harness::new_eframe(|cc| App::new(cc));
    harness.state_mut().open(picture.to_owned());
    harness
}

fn enter(harness: &mut Harness<'_, App>, label: &str, value: &str) {
    harness
        .get_by_role_and_label(Role::SpinButton, label)
        .click();
    harness.run_steps(3);
    harness.event(Event::Text(value.into()));
    harness.key_press(Key::Enter);
    harness.run_steps(3);
}

/// A copy of the test picture and the path of its G-code, which does not exist yet.
fn motif(name: &str) -> (PathBuf, PathBuf) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let picture = dir.join(format!("{name}.png"));
    let output = dir.join(format!("{name}.ngc"));
    fs::copy("tests/fixtures/motif.png", &picture).unwrap();
    _ = fs::remove_file(&output);
    (picture, output)
}

#[test]
fn previews_changes_and_saves_next_to_the_picture() {
    let (picture, output) = motif("motif.small");
    let mut harness = window(&picture);
    wait_for(&mut harness, "60 × 45 pixels, 10 × 7 mm");
    enter(&mut harness, "Width", "20");
    wait_for(&mut harness, "120 × 90 pixels, 20 × 15 mm");
    assert!(!output.exists(), "the preview must not write a file");

    harness.get_by_label("Save G-code").click();
    wait_for(&mut harness, "Saved as");
    let program = fs::read_to_string(output).unwrap();
    assert!(program.contains("(Size: 120 x 90 pixels"));
    assert!(program.ends_with("G0X0Y0 (Go home)\n"));
}

/// Swipes with one finger, sending the same events as the browser and the desktop.
fn swipe(harness: &mut Harness<'_, App>, from: Pos2, by: Vec2) {
    let touch = |phase, pos| Event::Touch {
        device_id: TouchDeviceId(0),
        id: TouchId(0),
        phase,
        pos,
        force: None,
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    harness.event(Event::PointerMoved(from));
    harness.event(button(from, true));
    harness.event(touch(TouchPhase::Start, from));
    harness.step();
    for step in 1..=10 {
        let pos = from + by * (step as f32 / 10.0);
        harness.event(Event::PointerMoved(pos));
        harness.event(touch(TouchPhase::Move, pos));
        harness.step();
    }
    harness.event(button(from + by, false));
    harness.event(Event::PointerGone);
    harness.event(touch(TouchPhase::End, from + by));
    harness.run_steps(3);
}

#[test]
fn swiping_over_a_setting_on_a_phone_scrolls_without_changing_it() {
    let mut harness = Harness::builder()
        .with_size([390.0, 660.0])
        .build_eframe(|cc| App::new(cc));
    harness.run_steps(3);
    let field = |harness: &Harness<'_, App>, label| {
        let node = harness.get_by_role_and_label(Role::SpinButton, label);
        (node.rect().center(), node.value().unwrap())
    };

    for label in ["Resolution", "Gray levels"] {
        let (before, value) = field(&harness, label);
        swipe(&mut harness, before, Vec2::new(5.0, -60.0));
        let (after, unchanged) = field(&harness, label);
        assert_eq!(unchanged, value, "{label}");
        assert!(after.y < before.y - 30.0, "{label} did not scroll");
        swipe(&mut harness, after, Vec2::new(5.0, 200.0));
    }

    let slider = |harness: &Harness<'_, App>| {
        let node = harness.get_by_role_and_label(Role::Slider, "Brightness");
        (
            node.rect().left_center() + Vec2::new(20.0, 0.0),
            node.rect(),
        )
    };
    let (from, before) = slider(&harness);
    swipe(&mut harness, from, Vec2::new(5.0, -60.0));
    assert_eq!(field(&harness, "Brightness").1, "0");
    assert!(slider(&harness).1.top() < before.top() - 30.0);

    // A tap on the name explains the setting.
    for open in [true, false] {
        harness
            .get_by_role_and_label(Role::Label, "Brightness")
            .click();
        harness.event(Event::PointerGone);
        harness.run_steps(3);
        let hint = harness.query_by_label_contains("lighter or darker");
        assert_eq!(hint.is_some(), open);
    }

    // Sideways still adjusts the value.
    let (from, _) = slider(&harness);
    swipe(&mut harness, from, Vec2::new(30.0, 5.0));
    assert_ne!(field(&harness, "Brightness").1, "0");
}

#[test]
fn asks_before_replacing_a_file() {
    let (picture, output) = motif("existing");
    fs::write(&output, "old").unwrap();
    let mut harness = window(&picture);
    wait_for(&mut harness, "60 × 45 pixels");

    harness.get_by_label("Save G-code").click();
    wait_for(&mut harness, "existing.ngc already exists");
    harness.get_by_label("Cancel").click();
    harness.run_steps(5);
    assert!(harness.query_by_label("Cancel").is_none());
    assert_eq!(fs::read_to_string(&output).unwrap(), "old");

    harness.get_by_label("Save G-code").click();
    wait_for(&mut harness, "existing.ngc already exists");
    harness.get_by_label("Replace").click();
    wait_for(&mut harness, "Saved as");
    assert_ne!(fs::read_to_string(&output).unwrap(), "old");
}

#[test]
fn recovers_from_settings_that_do_not_fit_the_picture() {
    let picture = Path::new(env!("CARGO_TARGET_TMPDIR")).join("strip.png");
    image::GrayImage::new(100, 1).save(&picture).unwrap();
    let mut harness = window(&picture);
    wait_for(&mut harness, "Error: The picture is too flat");
    enter(&mut harness, "Width", "100");
    wait_for(&mut harness, "600 × 6 pixels");
}

#[test]
fn reports_a_file_that_is_not_a_picture() {
    let mut harness = window(Path::new("Cargo.toml"));
    wait_for(&mut harness, "Error: Cargo.toml is not a readable picture");
}

#[derive(Default)]
struct Memory(HashMap<String, String>);

impl Storage for Memory {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }

    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }

    fn flush(&mut self) {}
}

#[test]
fn remembers_settings_but_not_the_brightness() {
    let mut memory = Memory::default();
    let mut harness = Harness::new_eframe(|cc| App::new(cc));
    enter(&mut harness, "Full power", "1000");
    enter(&mut harness, "Brightness", "40");
    harness.state_mut().save(&mut memory);

    let next = Harness::new_eframe(|cc| {
        cc.storage = Some(&memory);
        App::new(cc)
    });
    let value = |label| {
        next.get_by_role_and_label(Role::SpinButton, label)
            .value()
            .unwrap()
    };
    assert_eq!(value("Full power"), "1000");
    assert_eq!(value("Brightness"), "0");
}
