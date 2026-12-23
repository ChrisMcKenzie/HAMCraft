//! HAMCraft: a simpler channel-list builder and radio programmer.
//!
//! Options:
//!   --screenshot <file.png>   draw about 120 frames, save the window as a PNG, exit
//!   --page finder|channels|radio   which step to open on
//!   --run search|add|read|send|choose|fetching|ask   with --screenshot: do or show that first (practice radio only)
//!   --radio <name>            choose this radio, as named in the picker
//!   --look auto|light|dark    colours for this run
//!   --engine <folder> <data>  internal: become the helper that runs the original app's radio drivers
//!   --demo                    start with example channels (for pictures)
//!   <file.csv>                open a channel file at start

mod bandplan;
mod model;
mod radio;
mod repeaters;
mod stock;
mod ui;

use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let mut shot: Option<PathBuf> = None;
    let mut page = ui::Page::Channels;
    let mut demo = false;
    let mut run = None;
    let mut file: Option<PathBuf> = None;
    let mut radio = None;
    let mut look = None;
    if args.len() == 4 && args[1] == "--engine" {
        radio::engine::run_helper(&args[2], &args[3]);
    }
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" if i + 1 < args.len() => {
                shot = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--page" if i + 1 < args.len() => {
                page = match args[i + 1].as_str() {
                    "finder" => ui::Page::Finder,
                    "radio" => ui::Page::Program,
                    _ => ui::Page::Channels,
                };
                i += 1;
            }
            "--run" if i + 1 < args.len() => {
                run = Some(args[i + 1].clone());
                i += 1;
            }
            "--radio" if i + 1 < args.len() => {
                radio = Some(args[i + 1].clone());
                i += 1;
            }
            "--look" if i + 1 < args.len() => {
                look = Some(args[i + 1].clone());
                i += 1;
            }
            "--demo" => demo = true,
            "--help" | "-h" => {
                println!("Usage: hamcraft [channel-file.csv] [--page finder|channels|radio] [--demo] [--screenshot file.png]");
                return Ok(());
            }
            other if !other.starts_with("--") => file = Some(PathBuf::from(other)),
            other => {
                eprintln!("Unknown option: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("HAMCraft")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([1060.0, 640.0]);
    #[cfg(target_os = "macos")]
    {
        // Our own title bar shows behind the system's buttons: ui/titlebar.rs.
        viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    if let Ok(icon) = eframe::icon_data::from_png_bytes(ui::brand::ICON_PNG) {
        viewport = viewport.with_icon(icon);
    }
    let mut options = eframe::NativeOptions::default();
    if shot.is_some() {
        // A check must never get in the person's way: open without taking focus.
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
        #[cfg(target_os = "macos")]
        {
            options.event_loop_builder = Some(Box::new(|builder| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                builder.with_activate_ignoring_other_apps(false);
            }));
        }
    }
    options.viewport = viewport;

    eframe::run_native(
        "HAMCraft",
        options,
        Box::new(move |cc| {
            let mut app = ui::App::new(cc, ui::StartOptions { shot, page, demo, run, radio, look });
            if let Some(path) = file {
                app.open_path(&cc.egui_ctx, &path);
            }
            Ok(Box::new(app))
        }),
    )
}

/// Where the listing, safety copies and remembered choices are kept.
/// HAMCRAFT_DATA points it elsewhere, for tests.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("HAMCRAFT_DATA") {
        return PathBuf::from(dir);
    }
    current_folder(&dirs::data_dir().unwrap_or_else(std::env::temp_dir))
}

/// The app was first called Hamlist: its folder, with the safety copies, moves
/// along to the new name. If it can't be moved it is used where it is.
fn current_folder(base: &std::path::Path) -> PathBuf {
    let (new, old) = (base.join("HAMCraft"), base.join("Hamlist"));
    if !new.exists() && old.is_dir() && std::fs::rename(&old, &new).is_err() && !new.exists() {
        return old;
    }
    new
}

#[cfg(test)]
mod tests {
    #[test]
    fn old_folder_moves_along() {
        let base = std::env::temp_dir().join(format!("hamcraft-move-{}", std::process::id()));
        std::fs::create_dir_all(base.join("Hamlist/Safety copies")).unwrap();
        std::fs::write(base.join("Hamlist/Safety copies/a.img"), "kept").unwrap();
        let now = super::current_folder(&base);
        assert_eq!(now, base.join("HAMCraft"));
        assert_eq!(std::fs::read_to_string(now.join("Safety copies/a.img")).unwrap(), "kept");
        assert_eq!(super::current_folder(&base), now);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
