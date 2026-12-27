use std::{fs, path::Path, thread, time::Duration};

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
    panic!("„{text}“ did not appear");
}

fn window(picture: &Path) -> Harness<'static, App> {
    let mut harness = Harness::new_eframe(|cc| App::new(&cc.egui_ctx));
    let ctx = harness.ctx.clone();
    harness.state_mut().open(&ctx, picture.to_owned());
    harness
}

#[test]
fn converts_next_to_the_picture() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let picture = dir.join("motif.klein.png");
    let output = dir.join("motif.klein.ngc");
    fs::copy("tests/fixtures/motif.png", &picture).unwrap();
    _ = fs::remove_file(&output);

    let mut harness = window(&picture);
    wait_for(&mut harness, "motif.klein.png");
    harness.get_by_label("Konvertieren").click();
    wait_for(&mut harness, "60 × 45 Pixel, gespeichert als");

    let program = fs::read_to_string(output).unwrap();
    assert!(program.ends_with("G0 X0.0 Y0.0 (Go home)"));
}

#[test]
fn reports_a_file_that_is_not_a_picture() {
    let mut harness = window(Path::new("Cargo.toml"));
    wait_for(&mut harness, "Fehler: Cargo.toml ist kein lesbares Bild");
}
