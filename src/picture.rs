use std::{
    fs::File,
    io::{BufRead, BufReader, Seek},
    path::Path,
};

use anyhow::{Context as _, Result};
use image::{DynamicImage, GrayImage, ImageDecoder as _, ImageReader, Luma};

/// A picture in grayscale, ready to be scaled to engraving resolution.
pub struct Picture {
    on_white: GrayImage,
    /// Only for pictures with transparent areas.
    on_black: Option<GrayImage>,
}

impl Picture {
    pub fn new(picture: DynamicImage) -> Self {
        let rgba = picture.into_rgba8();
        let on = |background: u32| {
            GrayImage::from_fn(rgba.width(), rgba.height(), |x, y| {
                let [r, g, b, alpha] = rgba.get_pixel(x, y).0.map(u32::from);
                // ITU-R 601
                let gray = (r * 19595 + g * 38470 + b * 7471 + 0x8000) >> 16;
                Luma([((gray * alpha + background * (255 - alpha) + 127) / 255) as u8])
            })
        };
        let transparent = rgba.pixels().any(|pixel| pixel.0[3] != 255);
        Self {
            on_white: on(255),
            on_black: transparent.then(|| on(0)),
        }
    }

    /// Transparent areas get the shade that is not engraved: black for an inverted picture,
    /// otherwise white.
    pub fn gray(&self, inverted: bool) -> &GrayImage {
        match &self.on_black {
            Some(on_black) if inverted => on_black,
            _ => &self.on_white,
        }
    }
}

/// Reads a JPG or PNG file, turned upright as the camera recorded it.
pub fn read(path: &Path) -> Result<DynamicImage> {
    let name = path.display().to_string();
    let file = File::open(path).with_context(|| format!("Cannot read {name}"))?;
    decode(BufReader::new(file), &name)
}

/// Like [`read`], for the content of a file. `name` is used in error messages.
pub fn decode(content: impl BufRead + Seek, name: &str) -> Result<DynamicImage> {
    let reader = ImageReader::new(content)
        .with_guessed_format()
        .with_context(|| format!("Cannot read {name}"))?;
    let decode = || {
        let mut decoder = reader.into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        image::ImageResult::Ok(image)
    };
    decode().with_context(|| format!("{name} is not a readable picture"))
}
