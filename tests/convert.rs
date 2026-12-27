use image::{DynamicImage, GrayImage, Luma, Rgba, RgbaImage};
use picture2gcode::{
    gcode,
    raster::{Raster, flatten},
    settings::{MinMax, Settings},
};

/// The moves without header and footer.
fn moves(picture: &GrayImage, settings: &Settings) -> String {
    let raster = Raster::new(picture, settings).unwrap();
    let mut out = Vec::new();
    gcode::write(&mut out, &raster, settings, "", |_| {}).unwrap();
    let program = String::from_utf8(out).unwrap();
    let (_, body) = program.split_once("Power Mode)\n\n").unwrap();
    body.split_once("(Footer)").unwrap().0.to_owned()
}

/// 10 × 1 mm at 1 pixel/mm: one row of ten pixels.
fn one_row() -> Settings {
    Settings {
        pixels_per_mm: 1,
        ..Settings::default()
    }
}

/// `motif.ngc` was written by the Python version from the same picture and settings.
#[test]
fn matches_the_python_version() {
    let picture = flatten(image::open("tests/fixtures/motif.png").unwrap());
    let settings = Settings {
        intensity: MinMax { min: 8, max: 32 },
        speed: MinMax { min: 180, max: 530 },
        offset_x_mm: 3,
        offset_y_mm: 7,
        ..Settings::default()
    };
    let raster = Raster::new(&picture, &settings).unwrap();
    let mut out = Vec::new();
    let created = "27. December 2026, 22:14 Uhr";
    gcode::write(&mut out, &raster, &settings, created, |_| {}).unwrap();

    let expected = include_str!("fixtures/motif.ngc");
    let actual = String::from_utf8(out).unwrap();
    // The first line names the program and its version.
    assert_eq!(
        actual.split_once('\n').unwrap().1,
        expected.split_once('\n').unwrap().1
    );
}

#[test]
fn white_and_transparent_pictures_have_no_moves() {
    let white = GrayImage::from_pixel(10, 1, Luma([255]));
    assert_eq!(moves(&white, &one_row()), "");

    let transparent = RgbaImage::from_pixel(10, 1, Rgba([0, 0, 0, 0]));
    let picture = flatten(DynamicImage::ImageRgba8(transparent));
    assert_eq!(moves(&picture, &one_row()), "");
}

/// The Python version crashed on this row when it ran left to right.
#[test]
fn lone_pixel_at_the_right_edge_is_skipped() {
    let mut picture = GrayImage::from_pixel(10, 2, Luma([255]));
    picture.put_pixel(9, 0, Luma([0]));
    picture.put_pixel(9, 1, Luma([0]));
    let program = moves(&picture, &one_row());
    assert_eq!(program.matches("G0").count(), 4);
    assert!(!program.contains("G1"));
}

#[test]
fn full_power_reaches_the_configured_maximum() {
    let black = GrayImage::from_pixel(10, 1, Luma([0]));
    let settings = Settings {
        max_power: 1000,
        ..one_row()
    };
    assert!(moves(&black, &settings).contains(" S1000 "));
}

#[test]
fn picture_too_flat_for_one_row_is_an_error() {
    let strip = GrayImage::new(1000, 1);
    assert!(Raster::new(&strip, &Settings::default()).is_err());
}
