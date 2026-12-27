use std::convert::Infallible;

use eframe::egui::{Color32, ColorImage};

use crate::{
    raster::Raster,
    settings::Settings,
    toolpath::{Move, trace},
};

const LONGEST_SIDE: f32 = 1024.0;
const LASER_OFF: Color32 = Color32::from_rgb(15, 211, 250);

/// Draws the toolpath from the machine's origin: engraved lines in their gray value, moves
/// with the laser off in light blue.
pub fn render(raster: &Raster, settings: &Settings) -> ColorImage {
    let offset_x = (settings.offset_x_mm * settings.pixels_per_mm) as f32;
    let offset_y = (settings.offset_y_mm * settings.pixels_per_mm) as f32;
    let width = offset_x + raster.width() as f32;
    let height = offset_y + raster.height() as f32;
    let scale = LONGEST_SIDE / width.max(height);
    let mut canvas = Canvas(ColorImage::filled(
        [side(width * scale), side(height * scale)],
        Color32::WHITE,
    ));

    // Rows are drawn through the middle of their pixels.
    let to_canvas = |x: u32, y: u32| {
        [
            (offset_x + x as f32) * scale,
            (height - offset_y - y as f32 + 0.5) * scale,
        ]
    };
    let home = [0.0, height * scale];
    let mut from = home;
    let Ok(()) = trace(raster, |step| {
        from = match step {
            Move::NextRow { x, y } | Move::Line { x, y, level: 0 } => {
                let to = to_canvas(x, y);
                canvas.line(from, to);
                to
            }
            Move::Line { x, y, level } => {
                let to = to_canvas(x, y);
                canvas.band(from[0], to, scale, Color32::from_gray(255 - level));
                to
            }
        };
        Ok::<(), Infallible>(())
    });
    canvas.line(from, home);
    canvas.0
}

fn side(length: f32) -> usize {
    (length.round() as usize).max(1)
}

struct Canvas(ColorImage);

impl Canvas {
    /// A horizontal line from `from_x` to `to`, as thick as one row.
    fn band(&mut self, from_x: f32, to: [f32; 2], thickness: f32, color: Color32) {
        let [width, height] = self.0.resolution();
        let columns = span(from_x.min(to[0]), from_x.max(to[0]), width);
        let rows = span(to[1] - thickness / 2.0, to[1] + thickness / 2.0, height);
        for row in rows {
            self.0.pixels_mut()[row * width..][columns.clone()].fill(color);
        }
    }

    /// A line one canvas pixel wide.
    fn line(&mut self, from: [f32; 2], to: [f32; 2]) {
        let [width, height] = self.0.resolution();
        let [dx, dy] = [to[0] - from[0], to[1] - from[1]];
        let steps = dx.abs().max(dy.abs()).ceil().max(1.0);
        for i in 0..=steps as usize {
            let t = i as f32 / steps;
            let x = ((from[0] + dx * t) as usize).min(width - 1);
            let y = ((from[1] + dy * t) as usize).min(height - 1);
            self.0.pixels_mut()[y * width + x] = LASER_OFF;
        }
    }
}

/// The canvas pixels between two positions, at least one.
fn span(from: f32, to: f32, limit: usize) -> std::ops::Range<usize> {
    let start = (from.round() as usize).min(limit - 1);
    let end = (to.round() as usize).clamp(start + 1, limit);
    start..end
}
