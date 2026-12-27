use std::collections::BTreeMap;

use image::{DynamicImage, GrayImage, Luma, Rgba, RgbaImage};
use picture2gcode::{
    gcode,
    picture::{self, Picture},
    raster::Raster,
    settings::{MinMax, Settings},
    toolpath,
};

fn gray(image: GrayImage) -> Picture {
    Picture::new(DynamicImage::ImageLuma8(image))
}

fn program(raster: &Raster, settings: &Settings) -> String {
    let mut out = Vec::new();
    gcode::write(&mut out, raster, settings, "", |_| {}).unwrap();
    String::from_utf8(out).unwrap()
}

/// The moves without header and footer.
fn moves(picture: &Picture, settings: &Settings) -> String {
    let program = program(&Raster::new(picture, settings).unwrap(), settings);
    let (_, body) = program.split_once("(Dynamic laser power)\n").unwrap();
    body.split_once("M5").unwrap().0.to_owned()
}

/// Ten pixels per row at 1 pixel/mm.
fn small() -> Settings {
    Settings {
        width_mm: 10,
        pixels_per_mm: 1,
        ..Settings::default()
    }
}

/// Engraves the program like a machine would and returns the laser power of each pixel,
/// top row first.
fn engrave(program: &str, raster: &Raster, settings: &Settings) -> Vec<u32> {
    let (width, height) = (raster.width() as usize, raster.height() as usize);
    let mut material = vec![0; width * height];
    let mut command = 0.0;
    let mut state = BTreeMap::from([('X', 0.0), ('Y', 0.0), ('S', 0.0), ('F', 0.0)]);
    for line in program.lines() {
        let code = line.split('(').next().unwrap().trim();
        if code == "M5" {
            state.insert('S', 0.0);
        }
        if code.starts_with('M') || code.starts_with("G2") || code.starts_with("G9") {
            continue;
        }
        let from = state.clone();
        let starts: Vec<usize> = code
            .match_indices(|c: char| c.is_ascii_alphabetic())
            .map(|(index, _)| index)
            .chain([code.len()])
            .collect();
        for word in starts.windows(2).map(|range| &code[range[0]..range[1]]) {
            let value: f64 = word[1..].parse().unwrap();
            match word.as_bytes()[0] as char {
                'G' => command = value,
                letter => *state.get_mut(&letter).unwrap() = value,
            }
        }
        if state[&'S'] == 0.0 {
            continue;
        }
        assert_eq!(command, 1.0, "laser on in a rapid move: {line}");
        assert_eq!(from[&'Y'], state[&'Y'], "burned between rows: {line}");
        assert!(state[&'F'] > 0.0);
        let pixel = |mm: f64, offset_mm: u32| {
            let position = (mm - f64::from(offset_mm)) * f64::from(settings.pixels_per_mm);
            assert!((position - position.round()).abs() < 0.02, "{line}");
            position.round() as usize
        };
        let row = height - pixel(state[&'Y'], settings.offset_y_mm);
        let a = pixel(from[&'X'], settings.offset_x_mm);
        let b = pixel(state[&'X'], settings.offset_x_mm);
        for cell in &mut material[row * width..][a.min(b)..a.max(b)] {
            assert_eq!(*cell, 0, "burned twice: {line}");
            *cell = state[&'S'] as u32;
        }
    }
    material
}

#[test]
fn engraves_every_pixel_exactly_once_with_its_level() {
    let motif = Picture::new(picture::read("tests/fixtures/motif.png".as_ref()).unwrap());
    // Lone dots, gaps, dots at both edges and rows far apart.
    let mut dots = GrayImage::from_pixel(60, 8, Luma([255]));
    for (x, y) in [(0, 0), (59, 1), (0, 3), (59, 3), (30, 3), (31, 4), (5, 7)] {
        dots.put_pixel(x, y, Luma([0]));
    }
    for picture in [&motif, &gray(dots)] {
        for (offset, run_up_mm, dithering) in
            [(0, 0, false), (0, 2, false), (1, 2, true), (7, 2, false)]
        {
            let settings = Settings {
                intensity: MinMax { min: 10, max: 90 },
                offset_x_mm: offset,
                offset_y_mm: offset,
                run_up_mm,
                dithering,
                max_power: 1000,
                ..Settings::default()
            };
            let raster = Raster::new(picture, &settings).unwrap();
            let program = program(&raster, &settings);
            assert!(!program.contains("X-"), "left of the origin");

            let burned = engrave(&program, &raster, &settings);
            for (level, power) in raster.rows().flatten().zip(burned) {
                let expected = match level {
                    0 => 0.0,
                    _ => 100.0 + 800.0 * f64::from(*level) / 255.0,
                };
                assert!((f64::from(power) - expected).abs() <= 0.5);
            }
        }
    }
}

#[test]
fn writes_short_lines_and_starts_rows_at_the_nearer_end() {
    let mut picture = GrayImage::from_pixel(10, 3, Luma([255]));
    for x in 6..10 {
        picture.put_pixel(x, 0, Luma([0]));
    }
    picture.put_pixel(7, 0, Luma([255]));
    picture.put_pixel(9, 1, Luma([0]));
    picture.put_pixel(1, 2, Luma([0]));
    let settings = Settings {
        offset_x_mm: 1,
        ..small()
    };
    assert_eq!(
        moves(&gray(picture), &settings),
        "G0X5Y3\n\
         G1X7F500\n\
         X8S255\n\
         G0X9S0\n\
         G1X11S255\n\
         X13S0\n\
         G0Y2\n\
         G1X11\n\
         X10S255\n\
         X8S0\n\
         G0X5Y1\n\
         G1X3\n\
         X2S255\n\
         X0S0\n"
    );
}

#[test]
fn run_up_stops_at_the_origin() {
    let black = gray(GrayImage::from_pixel(10, 1, Luma([0])));
    assert_eq!(moves(&black, &small()), "G0X0Y1\nG1X10S255F500\nX12S0\n");
}

#[test]
fn blank_areas_have_no_moves() {
    let transparent = RgbaImage::from_pixel(10, 1, Rgba([0, 0, 0, 0]));
    let transparent = Picture::new(DynamicImage::ImageRgba8(transparent));
    let white = gray(GrayImage::from_pixel(10, 1, Luma([255])));
    let black = gray(GrayImage::from_pixel(10, 1, Luma([0])));
    for dithering in [false, true] {
        for (brightness, contrast) in [(0, 0), (-100, -100), (100, 100)] {
            for (picture, invert) in [
                (&white, false),
                (&black, true),
                (&transparent, false),
                (&transparent, true),
            ] {
                let settings = Settings {
                    dithering,
                    brightness,
                    contrast,
                    invert,
                    ..small()
                };
                assert_eq!(moves(picture, &settings), "", "{settings:?}");
            }
        }
    }
}

/// The burn level of a plain gray picture.
fn level(value: u8, settings: Settings) -> u8 {
    let picture = gray(GrayImage::from_pixel(10, 1, Luma([value])));
    let settings = Settings {
        gray_levels: 20,
        ..settings
    };
    let raster = Raster::new(&picture, &settings).unwrap();
    raster.rows().next().unwrap()[0]
}

#[test]
fn brightness_contrast_and_invert_change_the_shades() {
    let brightness = |brightness| Settings {
        brightness,
        ..small()
    };
    assert!(level(128, brightness(50)) < level(128, small()));
    assert!(level(128, brightness(-50)) > level(128, small()));

    let contrast = |contrast| Settings {
        contrast,
        ..small()
    };
    assert!(level(64, contrast(50)) > level(64, small()));
    assert!(level(192, contrast(50)) < level(192, small()));
    assert!(level(64, contrast(-50)) < level(64, small()));

    let inverted = Settings {
        invert: true,
        ..small()
    };
    assert_eq!(level(255, inverted), 255);
}

/// The file is stored lying on its side, with the note "turn right" like from a phone.
#[test]
fn turns_phone_photos_upright() {
    let image = picture::read("tests/fixtures/phone.jpg".as_ref()).unwrap();
    assert_eq!((image.width(), image.height()), (16, 32));
    let image = image.into_luma8();
    assert!(image.get_pixel(8, 4).0[0] < 50, "the top is black");
    assert!(image.get_pixel(8, 28).0[0] > 200, "the bottom is white");
}

#[test]
fn estimates_the_time_from_the_speed() {
    let black = gray(GrayImage::from_pixel(100, 100, Luma([0])));
    let settings = Settings {
        width_mm: 100,
        pixels_per_mm: 1,
        speed: MinMax {
            min: 500,
            max: 1000,
        },
        run_up_mm: 0,
        ..Settings::default()
    };
    // 100 rows of 100 mm at 500 mm/min, plus 199 mm between the rows and to the first one.
    let minutes = toolpath::minutes(&Raster::new(&black, &settings).unwrap(), &settings);
    assert!((minutes - 20.199).abs() < 0.001, "{minutes}");
}

#[test]
fn black_uses_the_full_range_at_every_number_of_gray_levels() {
    let mut picture = GrayImage::from_pixel(10, 1, Luma([255]));
    picture.put_pixel(0, 0, Luma([0]));
    let picture = gray(picture);
    for gray_levels in 1..=20 {
        let settings = Settings {
            gray_levels,
            ..small()
        };
        let raster = Raster::new(&picture, &settings).unwrap();
        let row = raster.rows().next().unwrap();
        assert_eq!((row[0], row[9]), (255, 0), "{gray_levels} gray levels");
    }
}

#[test]
fn dithering_keeps_the_brightness() {
    let settings = Settings {
        width_mm: 100,
        pixels_per_mm: 1,
        dithering: true,
        ..Settings::default()
    };
    for shade in [10_u8, 64, 128, 200, 245] {
        let picture = gray(GrayImage::from_pixel(100, 100, Luma([shade])));
        let raster = Raster::new(&picture, &settings).unwrap();
        let dots = raster.rows().flatten().filter(|&&level| level == 255);
        let expected = 10_000.0 * f64::from(255 - shade) / 255.0;
        let difference = dots.count() as f64 - expected;
        assert!(difference.abs() < 100.0, "shade {shade}: {difference}");
    }
}

#[test]
fn picture_too_flat_for_one_row_is_an_error() {
    let strip = gray(GrayImage::new(1000, 1));
    assert!(Raster::new(&strip, &Settings::default()).is_err());
}
