use std::io::{self, Write};

use crate::{
    raster::Raster,
    settings::{MinMax, Settings},
    toolpath::{Move, trace},
};

/// Writes the program for grbl 1.1 laser mode. `created` goes into the header comment;
/// `progress` receives values from 0 to 1.
pub fn write(
    out: &mut impl Write,
    raster: &Raster,
    settings: &Settings,
    created: &str,
    mut progress: impl FnMut(f32),
) -> io::Result<()> {
    write_header(out, raster, settings, created)?;

    let height = raster.height();
    let top = settings.offset_y_mm * settings.pixels_per_mm + height;
    let power = |level| {
        let percent = interpolate(settings.intensity, level);
        (percent * f64::from(settings.max_power) / 100.0).round() as u32
    };
    // Dark pixels need the slow end of the range.
    let slow_to_fast = MinMax {
        min: settings.speed.max,
        max: settings.speed.min,
    };
    let feed = |level| interpolate(slow_to_fast, level).round() as u32;

    let mut words = Words::new(out, settings.pixels_per_mm);
    trace(raster, settings, |step| match step {
        Move::Rapid { x, y } => {
            progress((top - y) as f32 / height as f32);
            words.write("G0", x, y, 0, None)
        }
        Move::RunUp { x, y, level } => words.write("G1", x, y, 0, Some(feed(level))),
        Move::Burn { x, y, level } => words.write("G1", x, y, power(level), Some(feed(level))),
    })?;

    write!(out, "M5 (Laser off)\nG0X0Y0 (Go home)\n")?;
    progress(1.0);
    Ok(())
}

fn write_header(
    out: &mut impl Write,
    raster: &Raster,
    settings: &Settings,
    created: &str,
) -> io::Result<()> {
    let (width, height) = (raster.width(), raster.height());
    let width_mm = settings.width_mm;
    let height_mm = u64::from(width_mm) * u64::from(height) / u64::from(width);
    writeln!(
        out,
        "(Picture2GCode v{}, {created})",
        env!("CARGO_PKG_VERSION")
    )?;
    writeln!(
        out,
        "(Size: {width} x {height} pixels, {width_mm} x {height_mm} mm, {} pixels/mm)",
        settings.pixels_per_mm
    )?;
    if settings.dithering {
        writeln!(out, "(Dithering)")?;
    } else {
        writeln!(out, "(Gray levels: {})", settings.gray_levels)?;
    }
    let MinMax { min, max } = settings.intensity;
    let max_power = settings.max_power;
    writeln!(out, "(Intensity: {min} to {max} % of S{max_power})")?;
    let MinMax { min, max } = settings.speed;
    writeln!(out, "(Speed: {min} to {max} mm/min)")?;
    writeln!(
        out,
        "(Offset: X {} mm, Y {} mm, run-up {} mm)",
        settings.offset_x_mm, settings.offset_y_mm, settings.run_up_mm
    )?;
    write!(
        out,
        "M5 (Laser off)\n\
         G21 (Millimeters)\n\
         G90 (Absolute positions)\n\
         M4S0 (Dynamic laser power)\n"
    )
}

/// The value for a burn level: `min` at 0, `max` at 255.
fn interpolate(range: MinMax, level: u8) -> f64 {
    let (min, max) = (f64::from(range.min), f64::from(range.max));
    min + (max - min) * f64::from(level) / 255.0
}

/// Writes moves without the words that repeat the previous line. The machine remembers them,
/// and short lines keep the serial connection from slowing down fast rows.
struct Words<'a, W> {
    out: &'a mut W,
    pixels_per_mm: u32,
    command: &'static str,
    x: Option<u32>,
    y: Option<u32>,
    power: u32,
    feed: Option<u32>,
}

impl<'a, W: Write> Words<'a, W> {
    /// Continues after the header, which has set the power to 0.
    fn new(out: &'a mut W, pixels_per_mm: u32) -> Self {
        Self {
            out,
            pixels_per_mm,
            command: "",
            x: None,
            y: None,
            power: 0,
            feed: None,
        }
    }

    fn write(
        &mut self,
        command: &'static str,
        x: u32,
        y: u32,
        power: u32,
        feed: Option<u32>,
    ) -> io::Result<()> {
        if self.command != command {
            self.command = command;
            write!(self.out, "{command}")?;
        }
        if self.x.replace(x) != Some(x) {
            self.position('X', x)?;
        }
        if self.y.replace(y) != Some(y) {
            self.position('Y', y)?;
        }
        if self.power != power {
            self.power = power;
            write!(self.out, "S{power}")?;
        }
        if let Some(feed) = feed
            && self.feed.replace(feed) != Some(feed)
        {
            write!(self.out, "F{feed}")?;
        }
        writeln!(self.out)
    }

    /// Millimeters with up to three decimals.
    fn position(&mut self, axis: char, pixels: u32) -> io::Result<()> {
        let pixels_per_mm = u64::from(self.pixels_per_mm);
        let microns = (u64::from(pixels) * 1000 + pixels_per_mm / 2) / pixels_per_mm;
        write!(self.out, "{axis}{}", microns / 1000)?;
        match microns % 1000 {
            0 => Ok(()),
            rest if rest % 100 == 0 => write!(self.out, ".{}", rest / 100),
            rest if rest % 10 == 0 => write!(self.out, ".{:02}", rest / 10),
            rest => write!(self.out, ".{rest:03}"),
        }
    }
}
