use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use eframe::{
    App as _, Storage,
    egui::{Event, Key, accesskit::Role},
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
    let ctx = harness.ctx.clone();
    harness.state_mut().open(&ctx, picture.to_owned());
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
