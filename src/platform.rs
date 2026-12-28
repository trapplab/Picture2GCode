//! What differs between the desktop and the browser: the file dialog, reading and saving files,
//! and where the [`Worker`](crate::worker::Worker) runs. Both modules offer the same functions.

#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
pub use desktop::*;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::*;
