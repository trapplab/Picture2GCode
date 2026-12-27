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
        let levels = burn_levels(settings.gray_levels);
        for value in image.iter_mut() {
            *value = levels[usize::from(*value)];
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

/// Burn level for each gray value, reduced to `gray_levels` steps above "off".
fn burn_levels(gray_levels: u32) -> [u8; 256] {
    let step = (255.0 / f64::from(gray_levels)).round_ties_even();
    std::array::from_fn(|gray| {
        let darkness = (255 - gray) as f64;
        ((step - 1.0) * (darkness / step).round_ties_even()) as u8
    })
}
