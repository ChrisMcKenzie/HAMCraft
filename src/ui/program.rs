//! Step 3: copy channels from the radio, or send the list to it.

use super::*;
use crate::radio::{self, PortInfo, Source};

#[derive(Clone, PartialEq, Eq)]
pub enum Confirm {
    None,
    ReadReplace,
    Write,
    PutBack(PathBuf),
}

pub struct ProgState {
    pub ports: Vec<PortInfo>,
    pub port: String,
    pub confirm: Confirm,
    pub read_adds: bool,
    pub log: Vec<(bool, String)>,
    pub last_backup: Option<PathBuf>,
    /// Something the person has to do before the job can go on.
    pub asking: Option<(String, String, std::sync::mpsc::Sender<bool>)>,
}

impl ProgState {
    pub fn new() -> Self {
        let ports = radio::list_ports();
        let port = ports.iter().find(|p| p.likely).or(ports.first()).map(|p| p.path.clone()).unwrap_or_default();
        ProgState { ports, port, confirm: Confirm::None, read_adds: false, log: Vec::new(), last_backup: None, asking: None }
    }

    fn refresh(&mut self) {
        self.ports = radio::list_ports();
        if !self.ports.iter().any(|p| p.path == self.port) {
            self.port = self.ports.iter().find(|p| p.likely).or(self.ports.first()).map(|p| p.path.clone()).unwrap_or_default();
        }
    }

    fn port_label(&self) -> String {
        self.ports.iter().find(|p| p.path == self.port).map(|p| p.label.clone()).unwrap_or_else(|| "Choose a cable…".into())
    }
}

impl App {
    pub(super) fn program_page(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy.is_some();
        let count = self.rows.iter().filter(|r| r.mem.freq > 0).count();
        let radio = self.radio();
        page_head(ui, "Program radio", "Copy the channels that are in your radio, or send your list to it.", |_| {});
        egui::Panel::left("prog_left")
            .resizable(false)
            .exact_size(372.0)
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 12, top: 0, bottom: 0 }))
            .show(ui, |ui| {
                card(ui, |ui| {
                    ui.set_min_height(ui.available_height());
                    ui.set_width(ui.available_width());
                    ui.label(title("Connect your radio", 17.0));
                    ui.add_space(2.0);
                    for (n, text) in [
                        ("1", "Switch the radio off and plug the programming cable firmly into it and into this computer."),
                        ("2", "Switch the radio on and turn the volume up a little."),
                        ("3", "Pick a quiet channel so nothing is being received."),
                    ] {
                        ui.horizontal_top(|ui| {
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 11.0, pal().accent_soft);
                            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, n, egui::FontId::proportional(13.0), pal().accent);
                            ui.add(egui::Label::new(text).wrap());
                        });
                    }
                    ui.add_space(8.0);
                    ui.separator();
                    ui.label(muted("Radio model"));
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(egui::vec2(220.0, 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_min_width(220.0);
                            ui.add(egui::Label::new(title(radio.label, 16.0)).truncate()).on_hover_text(radio.label);
                        });
                        if ui.add_enabled(!busy, egui::Button::new("Change…")).clicked() {
                            self.picker.show();
                        }
                    });
                    if !radio.also.is_empty() {
                        ui.label(muted(format!("Also for: {}", radio.also)).size(12.0));
                    }
                    ui.add_space(4.0);
                    ui.label(muted("Cable"));
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("port").width(212.0).truncate().selected_text(if radio.driver.is_some() && self.prog.port == radio::link::PRACTICE_PORT { "Choose a cable…".into() } else { self.prog.port_label() }).show_ui(ui, |ui| {
                            for p in self.prog.ports.clone() {
                                if p.practice && radio.driver.is_some() {
                                    continue;
                                }
                                ui.selectable_value(&mut self.prog.port, p.path.clone(), p.label.clone()).on_hover_text(p.path);
                            }
                        });
                        if ui.button("Look again").on_hover_text("Search for cables again after plugging one in").clicked() {
                            self.prog.refresh();
                        }
                    });
                    if self.prog.ports.iter().filter(|p| !p.practice).count() == 0 {
                        let hint = if radio.driver.is_none() { " You can still try everything with the practice radio." } else { "" };
                        ui.label(RichText::new(format!("No cable found yet. Plug it in and press \"Look again\".{hint}")).color(pal().warn).size(12.5));
                    }
                    if radio.driver.is_some() {
                        ui.add_space(8.0);
                        ui.separator();
                        let how = if self.picker.downloaded() {
                            "This radio is programmed with its driver from the free CHIRP project, which HAMCraft keeps on this computer."
                        } else {
                            "This radio is programmed with the help of the CHIRP app on this computer. Keep it installed; it doesn't need to be open."
                        };
                        ui.add(egui::Label::new(muted(how)).wrap());
                    }
                });
            });

        let mut want_read = false;
        let mut want_write = false;
        egui::CentralPanel::no_frame().show(ui, |ui| {
            // The practice radio only pretends to be one of the built-in models.
            let has_port = !self.prog.port.is_empty() && !(radio.driver.is_some() && self.prog.port == radio::link::PRACTICE_PORT);
            let half = (ui.available_width() - 8.0) / 2.0 - 34.0;
            ui.horizontal_top(|ui| {
                card(ui, |ui| {
                    ui.set_width(half);
                    ui.set_min_height(150.0);
                    ui.label(title("Copy from radio", 17.0));
                    ui.add(egui::Label::new(muted("Reads the channels that are in the radio now and shows them in your list. Nothing in the radio is changed.")).wrap());
                    ui.add_space(6.0);
                    if primary_button_enabled(ui, has_port && !busy, "Read from radio").clicked() {
                        want_read = true;
                    }
                });
                card(ui, |ui| {
                    ui.set_width(half);
                    ui.set_min_height(150.0);
                    ui.label(title("Send to radio", 17.0));
                    ui.add(egui::Label::new(muted(format!(
                        "Puts your {count} channels into the radio, replacing the channels it has. A safety copy of the radio is saved first."
                    ))).wrap());
                    ui.add_space(6.0);
                    if primary_button_enabled(ui, has_port && !busy && count > 0, "Send my channels to the radio").clicked() {
                        want_write = true;
                    }
                    if count == 0 {
                        ui.label(muted("Your list is empty, so there is nothing to send yet.").size(12.0));
                    } else if count > radio.count {
                        ui.label(RichText::new(format!("Only the first {} fit in this radio.", radio.count)).color(pal().warn).size(12.5));
                    }
                });
            });
            ui.add_space(8.0);
            card(ui, |ui| {
                ui.set_min_height(ui.available_height());
                ui.set_width(ui.available_width());
                ui.label(title("What happened", 17.0));
                ui.horizontal(|ui| {
                    let dir = radio::backup_dir();
                    if dir.is_dir() && ui.link("Show safety copies").clicked() {
                        let _ = std::process::Command::new("open").arg(&dir).spawn();
                    }
                    if ui
                        .add_enabled(has_port && !busy, egui::Button::new("Put a safety copy back…"))
                        .on_hover_text("Return the radio's channels to how they were before something was sent")
                        .clicked()
                    {
                        let start = self.prog.last_backup.as_ref().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or(dir);
                        let picked = rfd::FileDialog::new().add_filter("Safety copy", &["img", "json"]).set_title("Choose a safety copy").set_directory(start).pick_file();
                        if let Some(p) = picked {
                            self.prog.confirm = Confirm::PutBack(p);
                        }
                    }
                });
                if self.prog.log.is_empty() {
                    ui.label(muted("Nothing yet. Messages from reading and sending appear here."));
                }
                egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                    for (good, line) in &self.prog.log {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(if *good { "✓" } else { "⚠" }).color(if *good { pal().good } else { pal().bad }));
                            ui.label(line);
                        });
                    }
                });
            });
        });

        if want_read {
            if count > 0 {
                self.prog.confirm = Confirm::ReadReplace;
            } else {
                self.prog.read_adds = false;
                self.start_read(ui.ctx());
            }
        }
        if want_write {
            self.prog.confirm = Confirm::Write;
        }
        self.confirm_dialogs(ui.ctx());
        self.ask_dialog(ui.ctx());
    }

    /// Instructions for this radio, shown in the middle of a job.
    fn ask_dialog(&mut self, ctx: &egui::Context) {
        let Some((head, text, reply)) = &self.prog.asking else { return };
        let mut answer = None;
        modal(ctx, "ask").show(ctx, |ui| {
            ui.set_width(480.0);
            ui.label(title(head, 18.0));
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                ui.add(egui::Label::new(text.trim()).wrap());
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary_button(ui, "Continue").clicked() {
                    answer = Some(true);
                }
                if ui.button("Stop").clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(go) = answer {
            let _ = reply.send(go);
            self.prog.asking = None;
        }
    }

    fn target(&self) -> radio::Target {
        radio::Target { model: self.radio(), port: self.prog.port.clone(), app: self.picker.app() }
    }

    /// Asks from the job's thread, and waits there for the answer.
    fn asker(&self, ctx: &egui::Context) -> impl FnMut(&str, &str) -> bool + Send + 'static {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        move |title, text| {
            let (reply, answer) = channel();
            let _ = tx.send(JobMsg::Ask { title: title.into(), text: text.into(), reply });
            ctx.request_repaint();
            answer.recv().unwrap_or(false)
        }
    }

    fn confirm_dialogs(&mut self, ctx: &egui::Context) {
        match self.prog.confirm.clone() {
            Confirm::None => {}
            Confirm::ReadReplace => {
                let n = self.rows.iter().filter(|r| r.mem.freq > 0).count();
                let mut choice = 0;
                modal(ctx, "confirm_read").show(ctx, |ui| {
                    ui.set_width(430.0);
                    ui.label(title("Your list already has channels", 18.0));
                    ui.add(egui::Label::new(format!("There are {n} channels in your list. What should happen to them when the radio's channels arrive?")).wrap());
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, "Add the radio's channels").clicked() {
                            choice = 1;
                        }
                        if ui.button("Replace my list").clicked() {
                            choice = 2;
                        }
                        if ui.button("Cancel").clicked() {
                            choice = 3;
                        }
                    });
                });
                if choice > 0 {
                    self.prog.confirm = Confirm::None;
                    if choice < 3 {
                        self.prog.read_adds = choice == 1;
                        self.start_read(ctx);
                    }
                }
            }
            Confirm::PutBack(path) => {
                let mut choice = 0;
                modal(ctx, "confirm_back").show(ctx, |ui| {
                    ui.set_width(450.0);
                    ui.label(title("Put this safety copy back?", 18.0));
                    ui.label(path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
                    let what = if self.radio().driver.as_ref().is_some_and(|d| !d.live) {
                        "The radio goes back to how it was when this copy was made, including its settings."
                    } else {
                        "The channels in the radio will be replaced by the ones in this copy."
                    };
                    ui.add(egui::Label::new(format!("{what} What is in the radio now is saved as a new safety copy first.")).wrap());
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, "Yes, put it back").clicked() {
                            choice = 1;
                        }
                        if ui.button("Cancel").clicked() {
                            choice = 2;
                        }
                    });
                });
                if choice > 0 {
                    self.prog.confirm = Confirm::None;
                    if choice == 1 {
                        self.start_write(ctx, Source::SafetyCopy(path));
                    }
                }
            }
            Confirm::Write => {
                let radio = self.radio();
                let n = self.rows.iter().filter(|r| r.mem.freq > 0).count().min(radio.count);
                let warnings: usize = self.rows.iter().filter(|r| r.mem.freq > 0 && !radio.check(&r.mem).is_empty()).count();
                let mut choice = 0;
                modal(ctx, "confirm_write").show(ctx, |ui| {
                    ui.set_width(450.0);
                    ui.label(title("Send your channels to the radio?", 18.0));
                    ui.add(egui::Label::new(format!(
                        "The radio's {} channel slots will be replaced by your {n} channels. Its other settings stay as they are.",
                        radio.count
                    )).wrap());
                    ui.add(egui::Label::new(muted("First the radio is read and a safety copy is saved. Keep the cable still and don't touch the radio until it finishes.")).wrap());
                    if warnings > 0 {
                        ui.add(egui::Label::new(RichText::new(format!(
                            "{warnings} channels have a ⚠ note (see My channels). They will be adjusted to fit this radio or left out."
                        )).color(pal().warn)).wrap());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, "Yes, send them").clicked() {
                            choice = 1;
                        }
                        if ui.button("Cancel").clicked() {
                            choice = 2;
                        }
                    });
                });
                if choice > 0 {
                    self.prog.confirm = Confirm::None;
                    if choice == 1 {
                        self.start_write(ctx, Source::Channels(self.memories()));
                    }
                }
            }
        }
    }

    pub(super) fn start_read(&mut self, ctx: &egui::Context) {
        let target = self.target();
        let mut ask = self.asker(ctx);
        self.busy = Some(Busy { kind: BusyKind::Read, fraction: 0.0, text: "Talking to the radio…".into() });
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (tx2, ctx2) = (tx.clone(), ctx.clone());
            let mut progress = move |f: f32, t: &str| {
                let _ = tx2.send(JobMsg::Progress(f, t.to_string()));
                ctx2.request_repaint();
            };
            let res = radio::read_channels(&target, &mut progress, &mut ask);
            let _ = tx.send(JobMsg::ReadDone(res));
            ctx.request_repaint();
        });
    }

    pub(super) fn start_write(&mut self, ctx: &egui::Context, source: Source) {
        let target = self.target();
        let mut ask = self.asker(ctx);
        self.busy = Some(Busy { kind: BusyKind::Write, fraction: 0.0, text: "Talking to the radio…".into() });
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (tx2, ctx2) = (tx.clone(), ctx.clone());
            let mut progress = move |f: f32, t: &str| {
                let _ = tx2.send(JobMsg::Progress(f, t.to_string()));
                ctx2.request_repaint();
            };
            let res = radio::write_channels(&target, &source, &mut progress, &mut ask);
            let _ = tx.send(JobMsg::WriteDone(res));
            ctx.request_repaint();
        });
    }

    pub(super) fn on_read_done(&mut self, ctx: &egui::Context, res: Result<radio::ReadResult, String>) {
        match res {
            Ok(r) => {
                self.model = r.refined.unwrap_or(self.model);
                let n = r.channels.len();
                if !self.prog.read_adds {
                    self.rows.clear();
                    self.file_path = None;
                }
                let (added, skipped) = self.add_channels(r.channels);
                if !self.prog.read_adds {
                    self.dirty = false;
                }
                let mut msg = format!("Read {n} channels from the radio.");
                if self.prog.read_adds && skipped > 0 {
                    msg = format!("Read {n} channels from the radio; added {added} ({skipped} were already in your list).");
                }
                self.prog.log.push((true, msg.clone()));
                for note in r.notes {
                    self.prog.log.push((false, note));
                }
                if r.backup.is_some() {
                    self.prog.last_backup = r.backup;
                }
                self.say(ctx, msg, true);
                self.page = Page::Channels;
            }
            Err(e) => {
                self.prog.asking = None;
                self.prog.log.push((false, e.clone()));
                self.say(ctx, e, false);
            }
        }
    }

    pub(super) fn on_write_done(&mut self, ctx: &egui::Context, res: Result<radio::WriteResult, String>) {
        match res {
            Ok(r) => {
                self.model = r.refined.unwrap_or(self.model);
                let msg = format!("Done. {} channels are now in the radio. Switch it off and on again before using it.", r.written);
                self.prog.log.push((true, msg.clone()));
                for note in r.notes {
                    self.prog.log.push((false, note));
                }
                if r.backup.is_some() {
                    self.prog.last_backup = r.backup;
                }
                self.say(ctx, msg, true);
            }
            Err(e) => {
                self.prog.asking = None;
                self.prog.log.push((false, e.clone()));
                self.say(ctx, e, false);
            }
        }
    }
}
