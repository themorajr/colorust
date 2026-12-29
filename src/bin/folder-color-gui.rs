//! Started by the Explorer context menu. It is a separate program because the
//! subsystem is fixed at link time: this one never opens a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    folder_color::cli::run_gui()
}
