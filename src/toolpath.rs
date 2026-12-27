use std::convert::Infallible;

use crate::{raster::Raster, settings::Settings};

/// Positions are in pixels from the machine's origin, so they include the offset.
/// Pixel `n` of a row reaches from `n` to `n + 1`.
#[derive(Clone, Copy, Debug)]
pub enum Move {
    /// Laser off, as fast as the machine can.
    Rapid { x: u32, y: u32 },
    /// Laser off, at the speed of `level`: gains speed before a row and loses it after.
    RunUp { x: u32, y: u32, level: u8 },
    /// Laser on.
    Burn { x: u32, y: u32, level: u8 },
}

/// The engraving time without acceleration. How fast the machine crosses gaps is unknown, so
/// they count with the highest engraving speed.
pub fn minutes(raster: &Raster, settings: &Settings) -> f64 {
    let mut from = [0, 0];
    let mut pixels_per_feed = 0.0;
    let Ok(()) = trace(raster, settings, |step| {
        let (to, feed) = match step {
            Move::Rapid { x, y } => ([x, y], settings.speed.max.max(settings.speed.min)),
            Move::RunUp { x, y, level } | Move::Burn { x, y, level } => {
                ([x, y], settings.feed(level))
            }
        };
        let [dx, dy] = [0, 1].map(|axis| f64::from(to[axis].abs_diff(from[axis])));
        pixels_per_feed += dx.hypot(dy) / f64::from(feed);
        from = to;
        Ok::<(), Infallible>(())
    });
    pixels_per_feed / f64::from(settings.pixels_per_mm)
}

/// Visits every move, top row first. Each row starts at the end nearer to the laser; blank
/// rows are skipped. The run-up never goes left of the machine's origin.
pub fn trace<E>(
    raster: &Raster,
    settings: &Settings,
    mut visit: impl FnMut(Move) -> Result<(), E>,
) -> Result<(), E> {
    let offset_x = settings.offset_x_mm * settings.pixels_per_mm;
    let offset_y = settings.offset_y_mm * settings.pixels_per_mm;
    let run_up = settings.run_up_mm * settings.pixels_per_mm;

    let mut position = 0;
    for (row, y) in raster.rows().zip((1..=raster.height()).rev()) {
        let Some(first) = row.iter().position(|&level| level != 0) else {
            continue;
        };
        let end = row.iter().rposition(|&level| level != 0).unwrap_or(first) + 1;
        let y = offset_y + y;

        let left = offset_x + first as u32;
        let right = offset_x + end as u32;
        let outer_left = left.saturating_sub(run_up);
        let outer_right = right + run_up;
        let leftward = outer_right.abs_diff(position) < outer_left.abs_diff(position);

        let mut runs = row[first..end].chunk_by(|a, b| a == b);
        let (mut x, outer_start, outer_end, start_level, end_level) = if leftward {
            (right, outer_right, outer_left, row[end - 1], row[first])
        } else {
            (left, outer_left, outer_right, row[first], row[end - 1])
        };
        visit(Move::Rapid { x: outer_start, y })?;
        if outer_start != x {
            let level = start_level;
            visit(Move::RunUp { x, y, level })?;
        }
        while let Some(run) = if leftward {
            runs.next_back()
        } else {
            runs.next()
        } {
            let length = run.len() as u32;
            x = if leftward { x - length } else { x + length };
            visit(match run[0] {
                0 => Move::Rapid { x, y },
                level => Move::Burn { x, y, level },
            })?;
        }
        if outer_end != x {
            let (x, level) = (outer_end, end_level);
            visit(Move::RunUp { x, y, level })?;
        }
        position = outer_end;
    }
    Ok(())
}
