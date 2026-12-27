#[derive(Clone, Copy, Debug)]
pub struct MinMax {
    pub min: u32,
    pub max: u32,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub width_mm: u32,
    pub pixels_per_mm: u32,
    pub gray_levels: u32,
    /// Laser power in percent of `max_power`.
    pub intensity: MinMax,
    /// Feed rate in mm/min. Dark pixels are engraved slowly, light ones fast.
    pub speed: MinMax,
    pub offset_x_mm: u32,
    pub offset_y_mm: u32,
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
            intensity: MinMax { min: 100, max: 100 },
            speed: MinMax {
                min: 500,
                max: 1900,
            },
            offset_x_mm: 0,
            offset_y_mm: 0,
            max_power: 255,
        }
    }
}
