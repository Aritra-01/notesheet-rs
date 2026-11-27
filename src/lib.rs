//! NoteSheet - turn dark lecture slides into print-ready white sheets.
//!
//! The engine is written in Rust and compiled to WebAssembly, so every PDF is
//! processed inside the browser tab and never uploaded anywhere.
//!
//! * [`filters`]  - pixel algorithms (invert, smart invert, dodge, threshold)
//! * [`layout`]   - paper sizes, N-up sheet geometry, aspect fitting
//! * [`booklet`]  - saddle-stitch imposition
//! * [`settings`] - user settings and defaults
//!
//! With the `render` feature enabled, [`pdf`], [`raster`] and [`pipeline`] add
//! the full PDF-in / PDF-out pipeline.

pub mod booklet;
pub mod filters;
pub mod layout;
pub mod settings;

#[cfg(feature = "render")]
pub mod pdf;
#[cfg(feature = "render")]
pub mod pipeline;
#[cfg(feature = "render")]
pub mod raster;

#[cfg(target_arch = "wasm32")]
mod wasm;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_reported() {
        assert_eq!(super::version(), "1.0.0");
    }
}
