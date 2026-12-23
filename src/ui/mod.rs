//! The window: a header with three steps and one page per step.

pub mod brand;
mod channels;
mod finder;
mod picker;
mod program;
pub mod theme;
mod titlebar;

use crate::model::{self, Memory};
use crate::radio;
use crate::repeaters;
use eframe::egui::{self, Color32, RichText};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

pub use theme::{DIAL_AMBER, Look, SIGNAL_BLUE, pal};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Finder,
    Channels,
    Program,
}

/// One line of the channel list plus the text being typed into it.
pub struct Row {
    pub mem: Memory,
    pub freq_text: String,
    pub offset_text: String,
    pub selected: bool,
    pub freq_bad: bool,
    /// The frequency when typing started.
    pub freq_before: u64,
}

impl Row {
    pub fn new(mem: Memory) -> Self {
        Row {
            freq_text: if mem.freq == 0 { String::new() } else { model::pretty_freq(mem.freq) },
            offset_text: model::pretty_freq(mem.offset),
            freq_before: mem.freq,
            mem,
            selected: false,
            freq_bad: false,
        }
    }
}

pub enum JobMsg {
    Progress(f32, String),
    Found(Result<repeaters::SearchResult, String>),
    ReadDone(Result<radio::ReadResult, String>),
    WriteDone(Result<radio::WriteResult, String>),
    Radios(Result<Vec<radio::engine::Entry>, String>),
    Fetching(f32, String),
    Fetched(Result<PathBuf, String>),
    Ask { title: String, text: String, reply: Sender<bool> },
}

pub struct Toast {
    pub text: String,
    pub good: bool,
    pub until: f64,
}

pub struct App {
    pub page: Page,
    pub rows: Vec<Row>,
    pub focus_row: Option<usize>,
    pub show_details: bool,
    pub file_path: Option<PathBuf>,
    pub dirty: bool,
    pub model: &'static radio::Model,
    pub picker: picker::Picker,
    pub finder: finder::FinderState,
    pub prog: program::ProgState,
    pub toast: Option<Toast>,
    pub tx: Sender<JobMsg>,
    pub rx: Receiver<JobMsg>,
    pub busy: Option<Busy>,
    pub scroll_to: Option<usize>,
    ask_close: bool,
    may_close: bool,
    // --screenshot support
    run: Option<String>,
    shot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
    shot_result: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BusyKind {
    Search,
    Read,
    Write,
}

pub struct Busy {
    pub kind: BusyKind,
    pub fraction: f32,
    pub text: String,
}

pub struct StartOptions {
    pub shot: Option<PathBuf>,
    pub page: Page,
    pub demo: bool,
    pub run: Option<String>,
    pub radio: Option<String>,
    pub look: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: StartOptions) -> Self {
        apply_theme(&cc.egui_ctx);
        let (tx, rx) = channel();
        let mut app = App {
            page: opts.page,
            rows: Vec::new(),
            focus_row: None,
            show_details: false,
            file_path: None,
            dirty: false,
            model: &radio::MODELS[0],
            picker: picker::Picker::new(opts.shot.is_none(), opts.radio),
            finder: finder::FinderState::new(),
            prog: program::ProgState::new(),
            toast: None,
            tx,
            rx,
            busy: None,
            scroll_to: None,
            ask_close: false,
            may_close: false,
            run: opts.run,
            shot: opts.shot,
            frames: 0,
            shot_requested: false,
            shot_result: Arc::new(Mutex::new(None)),
        };
        if let Some(look) = &opts.look {
            app.picker.look = Look::named(look);
        }
        app.picker.look.apply(&cc.egui_ctx);
        app.load_radios(&cc.egui_ctx);
        if opts.demo {
            app.load_demo();
        }
        app
    }

    pub fn radio(&self) -> &'static radio::Model {
        self.model
    }

    pub fn say(&mut self, ctx: &egui::Context, text: impl Into<String>, good: bool) {
        let now = ctx.input(|i| i.time);
        self.toast = Some(Toast { text: text.into(), good, until: now + 6.0 });
    }

    /// Append channels to the list, skipping exact duplicates
    /// (same receive frequency, shift, offset and tone setup).
    pub fn add_channels(&mut self, mems: Vec<Memory>) -> (usize, usize) {
        let mut added = 0;
        let mut skipped = 0;
        for m in mems {
            let dup = self.rows.iter().any(|r| {
                r.mem.freq == m.freq
                    && r.mem.duplex == m.duplex
                    && r.mem.offset == m.offset
                    && r.mem.tmode == m.tmode
                    && r.mem.rtone == m.rtone
                    && r.mem.ctone == m.ctone
                    && r.mem.dtcs == m.dtcs
                    && r.mem.name == m.name
            });
            if dup {
                skipped += 1;
            } else {
                self.rows.push(Row::new(m));
                added += 1;
            }
        }
        if added > 0 {
            self.dirty = true;
        }
        (added, skipped)
    }

    pub fn memories(&self) -> Vec<Memory> {
        self.rows.iter().filter(|r| r.mem.freq > 0).map(|r| r.mem.clone()).collect()
    }

    fn load_demo(&mut self) {
        let lists = crate::stock::LISTS;
        let mut mems = lists[3].channels();
        mems.extend(lists[1].channels());
        mems.extend(lists[0].channels().into_iter().take(8));
        let mut rpt = Memory::default();
        rpt.name = "W1DEMO".into();
        rpt.freq = 146_940_000;
        rpt.duplex = "-".into();
        rpt.offset = 600_000;
        rpt.tmode = "Tone".into();
        rpt.rtone = 1000;
        rpt.comment = "Example repeater".into();
        mems.insert(0, rpt);
        self.add_channels(mems);
        self.dirty = false;
        self.finder.load_demo();
    }

    fn poll_jobs(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                JobMsg::Progress(f, t) => {
                    if let Some(b) = &mut self.busy {
                        b.fraction = f;
                        b.text = t;
                    }
                }
                JobMsg::Found(res) => {
                    self.busy = None;
                    self.finder.on_result(res);
                    if std::mem::take(&mut self.finder.add_found) {
                        let near = self.finder.results.iter().take(20).map(|(_, f)| f.mem.clone()).collect();
                        self.add_repeaters(near);
                        self.page = Page::Channels;
                    }
                }
                JobMsg::ReadDone(res) => {
                    self.busy = None;
                    self.on_read_done(ctx, res);
                }
                JobMsg::Radios(res) => self.on_radios(res),
                JobMsg::Fetching(part, text) => self.picker.fetching(part, text),
                JobMsg::Fetched(res) => self.on_fetched(ctx, res),
                JobMsg::Ask { title, text, reply } => {
                    if self.shot.is_some() {
                        let _ = reply.send(true); // practice only: nobody is there
                    } else {
                        self.page = Page::Program;
                        self.prog.asking = Some((title, text, reply));
                    }
                }
                JobMsg::WriteDone(res) => {
                    self.busy = None;
                    self.on_write_done(ctx, res);
                }
            }
        }
        if self.busy.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("sidebar")
            .resizable(false)
            .exact_size(224.0)
            .frame(egui::Frame::new().fill(pal().side).inner_margin(egui::Margin { left: 12, right: 12, top: 16, bottom: 14 }))
            .show_separator_line(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let n = self.rows.iter().filter(|r| r.mem.freq > 0).count();
                let items = [
                    (Page::Finder, Icon::Search, "Find repeaters", String::new()),
                    (Page::Channels, Icon::List, "My channels", if n > 0 { n.to_string() } else { String::new() }),
                    (Page::Program, Icon::Radio, "Program radio", String::new()),
                ];
                for (page, icon, label, badge) in items {
                    if nav_item(ui, self.page == page, icon, label, &badge).clicked() {
                        self.page = page;
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    if self.radio_card(ui).on_hover_text("Choose your radio").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.picker.show();
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        ui.label(title("Your radio", 12.0).color(pal().muted));
                    });
                    ui.add_space(10.0);
                    self.look_switch(ui);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        ui.label(title("Appearance", 12.0).color(pal().muted));
                    });
                });
            });
    }

    /// Auto, light or dark, as one row of three.
    fn look_switch(&mut self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 9.0, pal().side_over);
        let width = rect.width() / 3.0;
        for (i, (look, name, tip)) in Look::ALL.into_iter().enumerate() {
            let part = egui::Rect::from_min_size(rect.min + egui::vec2(width * i as f32, 0.0), egui::vec2(width, rect.height()));
            let resp = ui.interact(part, egui::Id::unique(("look", name)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = self.picker.look == look;
            if on {
                ui.painter().rect(part.shrink(2.0), 7.0, pal().card, egui::Stroke::new(1.0, pal().edge), egui::StrokeKind::Inside);
            } else if resp.has_focus() || resp.hovered() {
                ui.painter().rect_stroke(part.shrink(2.0), 7.0, egui::Stroke::new(1.0, pal().edge_over), egui::StrokeKind::Inside);
            }
            let (font, ink) = if on { (bold_font(12.5), pal().text) } else { (egui::FontId::proportional(12.5), pal().muted) };
            ui.painter().text(part.center(), egui::Align2::CENTER_CENTER, name, font, ink);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
            if resp.on_hover_text(tip).clicked() && !on {
                look.apply(ui.ctx());
                self.picker.look = look;
                self.picker.save(self.model);
            }
        }
    }

    /// The chosen radio and its cable, at the foot of the sidebar.
    fn radio_card(&self, ui: &mut egui::Ui) -> egui::Response {
        let radio = self.radio();
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 58.0), egui::Sense::click());
        let p = ui.painter();
        let edge = if resp.hovered() { pal().accent } else { pal().line };
        p.rect(rect, 10.0, pal().card, egui::Stroke::new(1.0, edge), egui::StrokeKind::Inside);
        let badge = egui::Rect::from_center_size(rect.left_center() + egui::vec2(27.0, 0.0), egui::vec2(32.0, 32.0));
        p.rect_filled(badge, 8.0, pal().accent_soft);
        draw_icon(p, Icon::Radio, badge.center(), 0.8, pal().accent);
        let cable = self.prog.ports.iter().any(|c| !c.practice);
        let left = badge.right() + 10.0;
        let clip = p.with_clip_rect(egui::Rect::from_min_max(egui::pos2(left, rect.top()), rect.max - egui::vec2(8.0, 0.0)));
        clip.text(egui::pos2(left, rect.center().y - 9.0), egui::Align2::LEFT_CENTER, radio.short, bold_font(13.5), pal().text);
        p.circle_filled(egui::pos2(left + 3.5, rect.center().y + 10.0), 3.5, if cable { pal().good } else { pal().edge });
        let line = if cable { "Cable connected" } else { "No cable yet" };
        p.text(egui::pos2(left + 12.0, rect.center().y + 10.0), egui::Align2::LEFT_CENTER, line, egui::FontId::proportional(12.0), pal().muted);
        resp
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        if let Some(t) = &self.toast {
            if now > t.until {
                self.toast = None;
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
            }
        }
        let busy = self.busy.as_ref().map(|b| (b.fraction, b.text.clone()));
        if busy.is_none() && self.toast.is_none() {
            return;
        }
        egui::Panel::bottom("footer")
            .frame(egui::Frame::new().fill(pal().card).inner_margin(egui::Margin::symmetric(18, 8)))
            .show(ui, |ui| {
                if let Some((f, text)) = busy {
                    ui.horizontal(|ui| {
                        ui.add(egui::ProgressBar::new(f).desired_width(260.0).fill(pal().fill));
                        ui.label(RichText::new(text).color(pal().text));
                    });
                } else if let Some(t) = &self.toast {
                    let (mark, col) = if t.good { ("✓", pal().good) } else { ("⚠", pal().bad) };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(mark).color(col).strong());
                        ui.label(RichText::new(&t.text).color(pal().text));
                    });
                }
            });
    }

    /// Never let the window close halfway through sending, and ask before
    /// throwing away a list that wasn't saved.
    fn guard_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.may_close && self.shot.is_none() {
            let sending = self.busy.as_ref().is_some_and(|b| b.kind == BusyKind::Write);
            if sending {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.prog.log.push((false, "Still sending to the radio. Wait until it finishes before closing.".into()));
                self.page = Page::Program;
            } else if self.dirty && self.rows.iter().any(|r| r.mem.freq > 0) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.ask_close = true;
            }
        }
        if !self.ask_close {
            return;
        }
        let mut choice = 0;
        modal(ctx, "confirm_close").show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(title("Save your channel list first?", 18.0));
            ui.add(egui::Label::new("The list has changes that aren't saved in a file yet.").wrap());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary_button(ui, "Save…").clicked() {
                    choice = 1;
                }
                if ui.button("Close without saving").clicked() {
                    choice = 2;
                }
                if ui.button("Cancel").clicked() {
                    choice = 3;
                }
            });
        });
        if choice == 1 {
            self.save_file(ctx);
        }
        if choice > 0 {
            self.ask_close = false;
        }
        if choice == 2 || (choice == 1 && !self.dirty) {
            self.may_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn screenshot_tick(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot.clone() else { return };
        if self.picker.loading() {
            ctx.request_repaint();
            return;
        }
        if let Some(step) = self.run.take() {
            self.prog.port = radio::link::PRACTICE_PORT.into();
            match step.as_str() {
                "search" => self.run_search(ctx),
                "add" => {
                    self.finder.add_found = true;
                    self.run_search(ctx);
                }
                "read" => self.start_read(ctx),
                "choose" => self.picker.show(),
                "fetching" => {
                    self.picker.show();
                    self.picker.fetching(0.4, "Getting Python, 11 of 27 MB".into());
                }
                "ask" => {
                    let (reply, _) = std::sync::mpsc::channel();
                    let text = "Your channels are ready, but the radio isn't listening yet. Nothing has been sent, so it is unchanged. Leave the cable in, switch the radio off and on again, then continue.";
                    self.prog.asking = Some(("Switch the radio off and on".into(), text.into(), reply));
                }
                _ => self.start_write(ctx, radio::Source::Channels(self.memories())),
            }
        }
        if self.busy.is_none() {
            self.frames += 1;
        }
        ctx.request_repaint();
        if self.frames >= 120 && !self.shot_requested {
            self.shot_requested = true;
            let slot = self.shot_result.clone();
            ctx.request_screenshot(move |img| {
                *slot.lock().unwrap() = Some(img);
            });
        }
        let got = self.shot_result.lock().unwrap().take();
        if let Some(img) = got {
            let [w, h] = img.resolution();
            let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            if let Err(e) = image::save_buffer(&path, &bytes, w as u32, h as u32, image::ColorType::Rgba8) {
                eprintln!("could not save screenshot: {e}");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::follow(&ctx);
        self.poll_jobs(&ctx);
        self.titlebar(ui, frame);
        self.sidebar(ui);
        self.footer(ui);
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::new().fill(pal().page).inner_margin(egui::Margin { left: 24, right: 24, top: 20, bottom: 20 }))
            .show(ui, |ui| match self.page {
                Page::Finder => self.finder_page(ui),
                Page::Channels => self.channels_page(ui),
                Page::Program => self.program_page(ui),
            });
        self.picker_window(&ctx);
        self.guard_close(&ctx);
        self.screenshot_tick(&ctx);
    }
}

const BOLD: &str = "bold";

pub fn bold_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name(BOLD.into()))
}

/// Text in the heavier weight, for headings and names.
pub fn title(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(bold_font(size)).color(pal().text)
}

/// The computer's own interface font in two weights, or the built-in one.
fn load_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let regular = fonts.families[&egui::FontFamily::Proportional].clone();
    let mut heavy = regular.clone();
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/SFNS.ttf") {
        let bytes: Arc<[u8]> = bytes.into();
        for (name, weight) in [("system", 400.0), ("system-bold", 640.0)] {
            let mut data = egui::FontData::from_owned(bytes.to_vec());
            data.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", weight)]);
            fonts.font_data.insert(name.into(), Arc::new(data));
        }
        fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "system".into());
        heavy.insert(0, "system-bold".into());
    }
    fonts.families.insert(egui::FontFamily::Name(BOLD.into()), heavy);
    ctx.set_fonts(fonts);
}

fn apply_theme(ctx: &egui::Context) {
    load_fonts(ctx);
    theme::install(ctx);
    ctx.all_styles_mut(|s| {
        use egui::{FontFamily::Proportional, FontId, TextStyle};
        s.text_styles.insert(TextStyle::Body, FontId::new(14.0, Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(14.0, Proportional));
        s.text_styles.insert(TextStyle::Heading, FontId::new(21.0, Proportional));
        s.text_styles.insert(TextStyle::Small, FontId::new(12.0, Proportional));
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.icon_width = 16.0;
        s.spacing.window_margin = egui::Margin::same(20);
        s.spacing.scroll = egui::style::ScrollStyle::thin();
    });
}

/// Table cells look like plain text until the pointer is over them.
pub fn quiet_cells(ui: &mut egui::Ui) {
    let w = &mut ui.visuals_mut().widgets;
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    w.inactive.bg_stroke = egui::Stroke::NONE;
    w.hovered.weak_bg_fill = pal().field_over;
    ui.spacing_mut().button_padding.x = 7.0;
}

/// A tick box that keeps its outline inside a quiet table.
pub fn tick(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::new(1.0, pal().edge);
    ui.checkbox(on, "")
}

/// A question on top of the page, with the same roomy edges everywhere.
pub fn modal(ctx: &egui::Context, id: &str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id)).frame(egui::Frame::window(&ctx.global_style()))
}

/// The name of the page, what it's for, and its main buttons on the right.
pub fn page_head(ui: &mut egui::Ui, name: &str, about: &str, buttons: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(title(name, 24.0));
            ui.label(muted(about));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), buttons);
    });
    ui.add_space(8.0);
}

#[derive(Clone, Copy)]
pub enum Icon {
    Search,
    List,
    File,
    Radio,
}

/// Line icons on a 24-point grid, drawn with shapes.
pub fn draw_icon(p: &egui::Painter, icon: Icon, c: egui::Pos2, scale: f32, color: Color32) {
    let at = |x: f32, y: f32| c + egui::vec2(x, y) * scale;
    let s = egui::Stroke::new(1.9 * scale, color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([at(a.0, a.1), at(b.0, b.1)], s);
    };
    let outline = |x: f32, y: f32, w: f32, h: f32| {
        let r = egui::Rect::from_min_size(at(x, y), egui::vec2(w, h) * scale);
        p.rect_stroke(r, 2.5 * scale, s, egui::StrokeKind::Middle);
    };
    match icon {
        Icon::Search => {
            p.circle_stroke(at(-1.5, -1.5), 6.5 * scale, s);
            line((3.3, 3.3), (8.5, 8.5));
        }
        Icon::List => {
            for y in [-6.0, 0.0, 6.0] {
                p.circle_filled(at(-7.5, y), 1.5 * scale, color);
                line((-3.5, y), (8.5, y));
            }
        }
        Icon::File => {
            outline(-6.5, -9.0, 13.0, 18.0);
            for y in [-3.5, 0.5, 4.5] {
                line((-3.0, y), (3.0, y));
            }
        }
        Icon::Radio => {
            outline(-6.0, -4.5, 12.0, 14.5);
            line((-3.5, -4.5), (-3.5, -11.0));
            line((-2.5, 0.0), (2.5, 0.0));
            p.circle_filled(at(0.0, 5.5), 1.7 * scale, color);
        }
    }
}

fn nav_item(ui: &mut egui::Ui, active: bool, icon: Icon, label: &str, badge: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::click());
    let p = ui.painter();
    let (ink, mark, font) = if active { (pal().text, pal().accent, bold_font(14.0)) } else { (pal().text, pal().muted, egui::FontId::proportional(14.0)) };
    if active {
        p.rect(rect, 9.0, pal().card, egui::Stroke::new(1.0, pal().line), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        p.rect_filled(rect, 9.0, pal().side_over);
    }
    draw_icon(p, icon, rect.left_center() + egui::vec2(21.0, 0.0), 0.78, mark);
    p.text(rect.left_center() + egui::vec2(40.0, 0.0), egui::Align2::LEFT_CENTER, label, font, ink);
    if !badge.is_empty() {
        p.text(rect.right_center() - egui::vec2(12.0, 0.0), egui::Align2::RIGHT_CENTER, badge, egui::FontId::proportional(12.5), pal().muted);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    primary_button_enabled(ui, true, text)
}

pub fn primary_button_enabled(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = pal().fill;
        w.hovered.weak_bg_fill = pal().fill_over;
        w.active.weak_bg_fill = pal().fill_over;
        for s in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            s.bg_stroke = egui::Stroke::NONE;
        }
        let mut text = title(text, 14.0).color(Color32::WHITE);
        if !enabled {
            // Plain grey with readable words, instead of a faded blue.
            let v = ui.visuals_mut();
            v.disabled_alpha = 1.0;
            v.widgets.noninteractive.weak_bg_fill = pal().line;
            v.widgets.inactive.weak_bg_fill = pal().line;
            text = text.color(pal().muted);
        }
        ui.add_enabled(enabled, egui::Button::new(text).min_size(egui::vec2(0.0, 34.0)))
    })
    .inner
}

pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(pal().card)
        .stroke(egui::Stroke::new(1.0, pal().line))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(16))
        .shadow(egui::Shadow { offset: [0, 1], blur: 3, spread: 0, color: Color32::from_black_alpha(10) })
        .show(ui, |ui| ui.vertical(add).inner)
        .inner
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(pal().muted)
}
