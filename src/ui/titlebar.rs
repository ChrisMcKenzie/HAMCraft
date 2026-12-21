//! Our own title bar. On a Mac the system's bar is see-through (see main.rs)
//! and only its three round buttons are left, so the bar here is drawn behind
//! them, as high as macOS makes it. Elsewhere it sits under the system's bar.

use super::*;

/// Where the system's window buttons are, in points from the top left.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Buttons {
    /// Height of their middle.
    pub middle: f32,
    /// Right end of the last one.
    pub right: f32,
}

const GAP: f32 = 14.0;
const HEIGHT: f32 = 32.0;

/// Height of the bar and where its contents start.
fn layout(buttons: Option<Buttons>) -> (f32, f32) {
    match buttons {
        Some(b) => ((b.middle * 2.0).clamp(28.0, 60.0), b.right + GAP),
        None => (HEIGHT, GAP),
    }
}

/// "my-channels.csv", and whether it has changes that aren't saved.
fn document(path: Option<&std::path::Path>, dirty: bool, count: usize) -> Option<(String, &'static str)> {
    let name = path.and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string());
    match name {
        Some(n) => Some((n, if dirty { "Edited" } else { "" })),
        None if count > 0 => Some(("New channel list".into(), if dirty { "Not saved yet" } else { "" })),
        None => None,
    }
}

impl App {
    pub(super) fn titlebar(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let zoom = ui.ctx().zoom_factor();
        let buttons = system_buttons(frame).map(|b| Buttons { middle: b.middle / zoom, right: b.right / zoom });
        let (height, left) = layout(buttons);
        egui::Panel::top("titlebar")
            .resizable(false)
            .exact_size(height)
            .frame(egui::Frame::new().fill(pal().side))
            .show_separator_line(true)
            .show(ui, |ui| {
                let bar = ui.max_rect();
                let resp = ui.interact(bar, egui::Id::unique("titlebar_drag"), egui::Sense::click_and_drag());
                if resp.double_clicked() {
                    let big = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!big));
                } else if resp.drag_started_by(egui::PointerButton::Primary) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                let size = 18.0;
                let mark = egui::Rect::from_center_size(egui::pos2(bar.left() + left + size / 2.0, bar.center().y), egui::Vec2::splat(size));
                brand::paint_mark(ui.painter(), mark);
                let words = ui.painter().layout_job(brand::name_job(13.5));
                let words_at = egui::pos2(mark.right() + 7.0, bar.center().y - words.size().y / 2.0);
                let words_end = words_at.x + words.size().x;
                ui.painter().galley(words_at, words, pal().text);

                let count = self.rows.iter().filter(|r| r.mem.freq > 0).count();
                if let Some((name, state)) = document(self.file_path.as_deref(), self.dirty, count) {
                    // In the middle of the window, or of what is left beside our name.
                    let room = 2.0 * (bar.center().x - words_end - 20.0);
                    let mut job = egui::text::LayoutJob::default();
                    let part = |font, color| egui::TextFormat { font_id: font, color, ..Default::default() };
                    job.append(&name, 0.0, part(bold_font(13.0), pal().text));
                    if !state.is_empty() {
                        job.append(&format!("  {state}"), 0.0, part(egui::FontId::proportional(12.5), pal().muted));
                    }
                    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(80.0));
                    let text = ui.painter().layout_job(job);
                    ui.painter().galley(bar.center() - text.size() / 2.0, text, pal().text);
                }
            });
    }
}

#[cfg(not(target_os = "macos"))]
fn system_buttons(_: &eframe::Frame) -> Option<Buttons> {
    None
}

/// None in full screen, where macOS puts the buttons away.
#[cfg(target_os = "macos")]
fn system_buttons(frame: &eframe::Frame) -> Option<Buttons> {
    use objc2_app_kit::{NSView, NSWindowButton, NSWindowStyleMask};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(handle) = frame.window_handle().ok()?.as_raw() else { return None };
    // SAFETY: the handle is our own window's view, alive while the frame is, and
    // drawing happens on the main thread.
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    let window = view.window()?;
    if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return None;
    }
    let zoom = window.standardWindowButton(NSWindowButton::ZoomButton)?;
    let place = zoom.convertRect_toView(zoom.bounds(), None);
    Some(Buttons {
        middle: (window.frame().size.height - place.origin.y - place.size.height / 2.0) as f32,
        right: (place.origin.x + place.size.width) as f32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_fits_the_buttons() {
        assert_eq!(layout(Some(Buttons { middle: 16.0, right: 70.0 })), (32.0, 84.0));
        assert_eq!(layout(Some(Buttons { middle: 2.0, right: 70.0 })).0, 28.0);
        assert_eq!(layout(None), (HEIGHT, GAP));
    }

    #[test]
    fn document_names() {
        let path = std::path::Path::new("/x/my-channels.csv");
        assert_eq!(document(Some(path), true, 3), Some(("my-channels.csv".into(), "Edited")));
        assert_eq!(document(Some(path), false, 0), Some(("my-channels.csv".into(), "")));
        assert_eq!(document(None, true, 3), Some(("New channel list".into(), "Not saved yet")));
        assert_eq!(document(None, false, 0), None);
    }
}
