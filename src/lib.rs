//! Converts pictures to G-code for laser engraving.
//!
//! [`picture::Picture`] → [`raster::Raster`] (burn level per pixel) → [`toolpath::trace`] →
//! [`gcode::write`] for the machine and [`preview::render`] for the screen.

pub mod app;
pub mod gcode;
pub mod picture;
pub mod preview;
pub mod raster;
pub mod settings;
pub mod toolpath;
