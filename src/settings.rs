use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MinMax {
    pub min: u32,
    pub max: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub width_mm: u32,
    pub pixels_per_mm: u32,
    /// Shades above "laser off". Not used with `dithering`.
    pub gray_levels: u32,
    /// Shows gray as a pattern of black dots.
    pub dithering: bool,
    /// Engraves the light areas, for materials that turn lighter.
    pub invert: bool,
    /// -100 to 100. Belongs to one picture, so it is not remembered.
    #[serde(skip)]
    pub brightness: i32,
    /// -100 to 100. Belongs to one picture, so it is not remembered.
    #[serde(skip)]
    pub contrast: i32,
    /// Laser power in percent of `max_power`.
    pub intensity: MinMax,
    /// Feed rate in mm/min. Dark pixels are engraved slowly, light ones fast.
    pub speed: MinMax,
    pub offset_x_mm: u32,
    pub offset_y_mm: u32,
    /// Distance before and after each row in which the laser is off, so the machine reaches
    /// its speed before it burns.
    pub run_up_mm: u32,
    /// S value the machine treats as full power (grbl `$30`).
    pub max_power: u32,
}

impl Default for Settings {
    /// Values for engraving wood.
    fn default() -> Self {
        Self {
            width_mm: 10,
            pixels_per_mm: 6,
            gray_levels: 6,
            dithering: false,
            invert: false,
            brightness: 0,
            contrast: 0,
            intensity: MinMax { min: 100, max: 100 },
            speed: MinMax {
                min: 500,
                max: 1900,
            },
            offset_x_mm: 0,
            offset_y_mm: 0,
            run_up_mm: 2,
            max_power: 255,
        }
    }
}

impl Settings {
    /// The S value for a burn level.
    pub fn power(&self, level: u8) -> u32 {
        let MinMax { min, max } = self.intensity;
        let percent = interpolate(min, max, level);
        (percent * f64::from(self.max_power) / 100.0).round() as u32
    }

    /// The feed rate in mm/min for a burn level.
    pub fn feed(&self, level: u8) -> u32 {
        interpolate(self.speed.max, self.speed.min, level).round() as u32
    }
}

/// `start` at level 0, `end` at level 255.
fn interpolate(start: u32, end: u32, level: u8) -> f64 {
    let (start, end) = (f64::from(start), f64::from(end));
    start + (end - start) * f64::from(level) / 255.0
}
