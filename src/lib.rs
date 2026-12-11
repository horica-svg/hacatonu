//! LaptopCare: health checks and safe cleanup for company Windows laptops.
//!
//! The binary in `main.rs` is a thin wrapper; everything lives in this library
//! so it can be exercised by unit and integration tests.

pub mod cleanup;
pub mod cli;
pub mod config;
pub mod entropy;
pub mod monitor;
pub mod paths;
pub mod reminder;
pub mod report;
pub mod rules;
