use anyhow::{Result, ensure};
use image::{
    DynamicImage, GrayImage, Luma,
    imageops::{self, FilterType},
};

use crate::settings::Settings;

/// 20 000 × 20 000 pixels: a 500 mm wide portrait at 20 pixels/mm still fits.
const MAX_PIXELS: u64 = 400_000_000;

/// The picture in engraving resolution. Each pixel holds its burn level:
/// 0 = laser off, 255 = darkest.
pub struct Raster(GrayImage);

impl Raster {
    pub fn new(picture: &GrayImage, settings: &Settings) -> Result<Self> {
        let width = settings.width_mm * settings.pixels_per_mm;
        let height = u64::from(width) * u64::from(picture.height()) / u64::from(picture.width());
        ensure!(height > 0, "The picture is too flat for this width.");
        ensure!(
            u64::from(width) * height <= MAX_PIXELS,
            "The picture is too large at this width and resolution."
        );

        let mut image = imageops::resize(picture, width, height as u32, FilterType::CatmullRom);
        if settings.dithering {
            dither(&mut image);
        } else {
            let levels = burn_levels(settings.gray_levels);
            for value in image.iter_mut() {
                *value = levels[usize::from(*value)];
            }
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

/// Converts to grayscale (ITU-R 601). Transparent areas become white, so they are not engraved.
pub fn flatten(picture: DynamicImage) -> GrayImage {
    let rgba = picture.into_rgba8();
    GrayImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, alpha] = rgba.get_pixel(x, y).0.map(u32::from);
        let gray = (r * 19595 + g * 38470 + b * 7471 + 0x8000) >> 16;
        Luma([((gray * alpha + 255 * (255 - alpha) + 127) / 255) as u8])
    })
}

/// Burn level for each gray value: `gray_levels` even steps from "off" to 255.
fn burn_levels(gray_levels: u32) -> [u8; 256] {
    let step = 255.0 / f64::from(gray_levels);
    std::array::from_fn(|gray| {
        let darkness = (255 - gray) as f64;
        ((darkness / step).round() * step).round() as u8
    })
}

/// Replaces gray values by burn levels 0 and 255 with Floyd–Steinberg dithering. Rows
/// alternate direction, which avoids diagonal patterns.
fn dither(image: &mut GrayImage) {
    let width = image.width() as usize;
    // Darkness still owed to each pixel, with a spare cell at both ends.
    let mut current = vec![0.0_f32; width + 2];
    let mut next = vec![0.0_f32; width + 2];
    for (y, row) in image.chunks_exact_mut(width).enumerate() {
        let leftward = y % 2 == 1;
        for i in 0..width {
            let x = if leftward { width - 1 - i } else { i };
            let darkness = f32::from(255 - row[x]) + current[x + 1];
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
