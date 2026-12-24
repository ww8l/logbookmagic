//! Core library for WW8L Logbook Magic.
//!
//! Every log, ADIF, matching, merge and scoring rule lives here so that every
//! platform runs the same tested code. This crate must never depend on Tauri
//! or any UI code.

pub mod adif;
pub mod export;
pub mod import;
pub mod logging;
pub mod lookup;
pub mod lossless;
pub mod store;
pub mod watch;

/// The library version, shown in the app's About box.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_set() {
        assert!(!version().is_empty());
    }
}
