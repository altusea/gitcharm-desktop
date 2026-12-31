//! GitCharm Desktop — a standalone, JetBrains-inspired Git client built with GPUI.

#![recursion_limit = "512"]

pub mod app;
pub mod diff;
pub mod git;
pub mod highlight;
pub mod reader;
pub mod state;
pub mod text_input;
pub mod theme;
mod views;

#[cfg(feature = "screenshot")]
pub mod snapshot;
