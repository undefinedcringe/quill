#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod document;
mod edit;
mod files;
mod highlight;
mod markdown;
mod reader;
mod theme;

use eframe::egui::ViewportBuilder;
use std::path::PathBuf;

const HELP: &str = "\
Quill, a Markdown reader and editor

Usage: quill [FILE | FOLDER]

A FILE that does not exist is created when you save.

  -h, --help       Show this help
  -V, --version    Show the version";

fn main() -> eframe::Result {
    let mut path = None;
    let mut options_done = false;
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--") if !options_done => options_done = true,
            Some("-h" | "--help") if !options_done => {
                println!("{HELP}");
                return Ok(());
            }
            Some("-V" | "--version") if !options_done => {
                println!("quill {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some(flag) if !options_done && flag.starts_with('-') => {
                eprintln!("Unknown option {flag}\n\n{HELP}");
                std::process::exit(2);
            }
            _ if path.is_some() => {
                eprintln!("Quill opens one file or folder at a time\n\n{HELP}");
                std::process::exit(2);
            }
            _ => path = Some(PathBuf::from(arg)),
        }
    }
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_app_id("quill")
            .with_title("Quill")
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([480.0, 320.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "quill",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc, path)))),
    )
}
