use std::io::{self, Write};

use crate::{
    raster::Raster,
    settings::Settings,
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
    let position = |pixels: u32, offset_mm: u32| {
        round4(f64::from(pixels) / f64::from(settings.pixels_per_mm) + f64::from(offset_mm))
    };
    let position_x = |x| position(x, settings.offset_x_mm);
    let position_y = |y| position(y, settings.offset_y_mm);
    let power = Power::new(settings);
    let feed_step = round4((f64::from(settings.speed.max) - f64::from(settings.speed.min)) / 255.0);

    // `{:?}` keeps the ".0" of whole numbers.
    trace(raster, |step| match step {
        Move::NextRow { x, y } => {
            progress((height - y) as f32 / height as f32);
            write!(
                out,
                "(turn off plasma an go into next Line)\nG0 X{:?} Y{:?}\n\n",
                position_x(x),
                position_y(y)
            )
        }
        Move::Line { x, y, level: 0 } => {
            write!(out, "G0 X{:?} Y{:?} S0\n\n", position_x(x), position_y(y))
        }
        Move::Line { x, y, level } => write!(
            out,
            "G1 X{:?} Y{:?} S{} F{:?}\n\n",
            position_x(x),
            position_y(y),
            power.at(level),
            f64::from(settings.speed.max) - f64::from(level) * feed_step
        ),
    })?;

    write!(
        out,
        "(Footer)\nM05\t\t(turn of Plasma)\nG0 X0.0 Y0.0 (Go home)"
    )?;
    progress(1.0);
    Ok(())
}

fn write_header(
    out: &mut impl Write,
    raster: &Raster,
    settings: &Settings,
    created: &str,
) -> io::Result<()> {
    let Settings {
        width_mm,
        pixels_per_mm,
        gray_levels,
        intensity,
        speed,
        offset_x_mm,
        offset_y_mm,
        max_power,
    } = settings;
    let (width, height) = (raster.width(), raster.height());
    let height_mm = u64::from(*width_mm) * u64::from(height) / u64::from(width);
    write!(
        out,
        "(Generated Code from Picture2GCode v{version})\n\
         (Selected Settings:)\n\
         (Size[Height x Width]:\t {height} x {width} pix | {height_mm} x {width_mm} mm)\n\
         (Pixels per mm:\t\t\t {pixels_per_mm})\n\
         (Gray levels:\t\t\t {gray_levels})\n\
         (Intensity:\t\t\t min: {}%,\t max: {}% | Plotter Laser GCode Setting: M3 0...{max_power})\n\
         (Speed:\t\t\t\t\t min {},\t max: {} )\n\
         (Offset:\t\t\t\t X {offset_x_mm},\t Y: {offset_y_mm} )\n\
         (Date:\t\t\t\t\t {created} )\n\n\n\
         M05\t(turn of Plasma)\n\
         G21\t(All units in mm)\n\n\
         G90\t(Absolute positioning)\n\
         M04 S0 (Enable M04 Dynamic Laser Power Mode)\n\n",
        intensity.min,
        intensity.max,
        speed.min,
        speed.max,
        version = env!("CARGO_PKG_VERSION"),
    )
}

/// Maps burn levels linearly onto the S range of the selected intensity.
struct Power {
    base: f64,
    step: f64,
}

impl Power {
    fn new(settings: &Settings) -> Self {
        let power = |percent: u32| f64::from(percent * settings.max_power) / 100.0;
        let base = power(settings.intensity.min);
        Self {
            base,
            step: round4((power(settings.intensity.max) - base) / 255.0),
        }
    }

    fn at(&self, level: u8) -> u32 {
        (f64::from(level) * self.step + self.base).round_ties_even() as u32
    }
}

fn round4(value: f64) -> f64 {
    (value * 1e4).round_ties_even() / 1e4
}
