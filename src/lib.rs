//! Core library behind `folder-color` (CLI) and `folder-color-gui` (Explorer).
//!
//! Everything runs once and exits: there is no daemon, no tray icon and no
//! state beyond `%LOCALAPPDATA%\folder-color` and the `HKCU` menu keys.

#[cfg(not(windows))]
compile_error!("folder-color only supports Windows; build with --target x86_64-pc-windows-msvc");

mod batch;
pub mod cache;
pub mod cli;
pub mod color;
pub mod error;
pub mod folder;
pub mod guard;
mod http;
pub mod icon;
pub mod ini;
pub mod marker;
pub mod menu;
pub mod picker;
pub mod update;
mod win;

pub use error::{Error, Result};
