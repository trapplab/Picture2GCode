//! Converts pictures to G-code for laser engraving.
//!
//! [`picture::Picture`] → [`raster::Raster`] (burn level per pixel) → [`toolpath::trace`] →
//! [`gcode::write`] for the machine and [`preview::render`] for the screen.
//!
//! The same window runs on the desktop and in the browser; [`platform`] holds the differences.

pub mod app;
pub mod gcode;
pub mod picture;
pub mod platform;
pub mod preview;
pub mod raster;
pub mod settings;
pub mod toolpath;
mod worker;
