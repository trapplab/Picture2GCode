use anyhow::{Result, ensure};
use image::{
    GrayImage,
    imageops::{self, FilterType},
};

use crate::{picture::Picture, settings::Settings};

/// 20 000 × 20 000 pixels: a 500 mm wide portrait at 20 pixels/mm still fits.
const MAX_PIXELS: u64 = 400_000_000;

/// The picture in engraving resolution. Each pixel holds its burn level:
/// 0 = laser off, 255 = darkest.
pub struct Raster(GrayImage);

impl Raster {
    pub fn new(picture: &Picture, settings: &Settings) -> Result<Self> {
        let picture = picture.gray(settings.invert);
        let width = settings.width_mm * settings.pixels_per_mm;
        let height = u64::from(width) * u64::from(picture.height()) / u64::from(picture.width());
        ensure!(height > 0, "The picture is too flat for this width.");
        ensure!(
            u64::from(width) * height <= MAX_PIXELS,
            "The picture is too large at this width and resolution."
        );

        let mut image = imageops::resize(picture, width, height as u32, FilterType::CatmullRom);
        let mut levels = darkness(settings);
        if !settings.dithering {
            let step = 255.0 / f64::from(settings.gray_levels);
            levels = levels.map(|level| ((f64::from(level) / step).round() * step).round() as u8);
        }
        for value in image.iter_mut() {
            *value = levels[usize::from(*value)];
        }
        if settings.dithering {
            dither(&mut image);
        }
        Ok(Self(image))
    }

    pub fn width(&self) -> u32 {
        self.0.width()
    }

    pub fn height(&self) -> u32 {
        self.0.height()
    }

    /// Rows from top to bottom.
    pub fn rows(&self) -> impl Iterator<Item = &[u8]> {
        self.0.chunks_exact(self.0.width() as usize)
    }
}

/// How dark each gray value gets engraved. Brightness and contrast bend the curve between
/// black and white but keep both ends, so a white background stays blank.
fn darkness(settings: &Settings) -> [u8; 256] {
    let gamma = 4_f64.powf(f64::from(-settings.brightness) / 100.0);
    let steepness = 4_f64.powf(f64::from(settings.contrast) / 100.0);
    std::array::from_fn(|gray| {
        let light = (gray as f64 / 255.0).powf(gamma);
        let (up, down) = (light.powf(steepness), (1.0 - light).powf(steepness));
        let light = up / (up + down);
        let dark = if settings.invert { light } else { 1.0 - light };
        (dark * 255.0).round() as u8
    })
}

/// Reduces the levels to 0 and 255 with Floyd–Steinberg dithering. Rows alternate direction,
/// which avoids diagonal patterns.
fn dither(image: &mut GrayImage) {
    let width = image.width() as usize;
    // Darkness still owed to each pixel, with a spare cell at both ends.
    let mut current = vec![0.0_f32; width + 2];
    let mut next = vec![0.0_f32; width + 2];
    for (y, row) in image.chunks_exact_mut(width).enumerate() {
        let leftward = y % 2 == 1;
        for i in 0..width {
            let x = if leftward { width - 1 - i } else { i };
            let darkness = f32::from(row[x]) + current[x + 1];
            row[x] = if darkness < 128.0 { 0 } else { 255 };
            let owed = (darkness - f32::from(row[x])) / 16.0;

            let (ahead, behind) = if leftward { (x, x + 2) } else { (x + 2, x) };
            current[ahead] += owed * 7.0;
            next[behind] += owed * 3.0;
            next[x + 1] += owed * 5.0;
            next[ahead] += owed;
        }
        std::mem::swap(&mut current, &mut next);
        next.fill(0.0);
    }
}
