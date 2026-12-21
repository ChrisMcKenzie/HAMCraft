//! Step 2: the channel list.

use super::*;
use crate::bandplan;
use crate::model::{DTCS_CODES, TONES, TUNING_STEPS, format_dtcs, format_step, format_tone};
use egui_extras::{Column, TableBuilder};

/// The plain-words names shown for the original's tone modes.
pub const TONE_KINDS: &[(&str, &str, &str)] = &[
    ("", "None", "No tone is sent or needed"),
    ("Tone", "Tone", "Send a tone so the repeater hears you (most repeaters)"),
    ("TSQL", "Tone squelch", "Send a tone and only listen to signals carrying it"),
    ("DTCS", "Digital code", "Send and expect a digital code (DCS)"),
    ("Cross", "Mixed", "Different tone or code each way. Set both in More settings"),
];

fn tone_kind_label(tmode: &str) -> &'static str {
    TONE_KINDS
        .iter()
        .find(|(k, _, _)| *k == tmode)
        .map(|(_, l, _)| *l)
        .unwrap_or(match tmode {
            "DTCS-R" => "Digital code (reversed)",
            "TSQL-R" => "Tone squelch (reversed)",
            _ => "Other",
        })
}

fn duplex_label(d: &str) -> &'static str {
    match d {
        "+" => "+ Plus",
        "-" => "− Minus",
        "split" => "Split",
        "off" => "Listen only",
        _ => "None",
    }
}

impl App {
    pub(super) fn channels_page(&mut self, ui: &mut egui::Ui) {
        if self.rows.is_empty() {
            self.welcome(ui);
            return;
        }
        page_head(ui, "My channels", "What will be in your radio, in this order. Click anything to change it.", |ui| {
            if primary_button(ui, "Program radio").clicked() {
                self.page = Page::Program;
            }
            if ui.add(egui::Button::new("Save…").min_size(egui::vec2(0.0, 34.0))).on_hover_text("Save this list as a channel file").clicked() {
                self.save_file(ui.ctx());
            }
            if ui.add(egui::Button::new("Open…").min_size(egui::vec2(0.0, 34.0))).on_hover_text("Open a channel file").clicked() {
                self.open_file(ui.ctx());
            }
        });
        self.channel_toolbar(ui);
        ui.add_space(6.0);
        if self.show_details && self.focus_row.map(|i| i < self.rows.len()).unwrap_or(false) {
            egui::Panel::right("details")
                .resizable(false)
                .exact_size(290.0)
                .show_separator_line(false)
                .frame(egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 0, top: 0, bottom: 0 }))
                .show(ui, |ui| self.details_panel(ui));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| {
            card(ui, |ui| {
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.set_min_width(ui.available_width().max(900.0));
                    self.channel_table(ui);
                });
            });
        });
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        ui.add_space(ui.available_height() * 0.10);
        ui.vertical_centered(|ui| {
            ui.label(title("Let's set up your radio", 30.0));
            ui.add_space(4.0);
            ui.label(muted("Build a channel list, then send it to your radio. Start with any of these:").size(15.5));
            ui.add_space(22.0);
        });
        let width = ((ui.available_width() - 3.0 * 14.0) / 4.0 - 34.0).clamp(150.0, 220.0);
        let total = 4.0 * (width + 34.0) + 3.0 * 14.0;
        let pad = ((ui.available_width() - total) / 2.0).max(0.0);
        let mut action: Option<u8> = None;
        ui.horizontal(|ui| {
            ui.add_space(pad);
            ui.spacing_mut().item_spacing.x = 14.0;
            let cards = [
                ("Find repeaters", "Look up the repeaters around your town and pick the ones you want.", "Find repeaters near me"),
                ("Ready-made lists", "FRS/GMRS, weather, MURS and calling frequencies, ready to add.", "Add a ready-made list"),
                ("Open a file", "Open a channel file you saved before, or one exported from another program.", "Open a channel file"),
                ("Copy my radio", "Read the channels that are in your radio right now.", "Read from my radio"),
            ];
            for (i, (name, text, button)) in cards.iter().enumerate() {
                egui::Frame::new()
                    .fill(pal().card)
                    .stroke(egui::Stroke::new(1.0, pal().line))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.set_height(190.0);
                        ui.vertical(|ui| {
                            welcome_icon(ui, i);
                            ui.add_space(4.0);
                            ui.label(title(*name, 17.0));
                            ui.label(muted(*text));
                            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                                if i == 1 {
                                    let b = egui::Button::new(title(format!("{button}  ⏷"), 14.0).color(Color32::WHITE))
                                        .fill(pal().fill)
                                        .stroke(egui::Stroke::NONE)
                                        .min_size(egui::vec2(0.0, 34.0));
                                    egui::containers::menu::MenuButton::from_button(b).ui(ui, |ui| self.stock_menu(ui));
                                } else if primary_button(ui, button).clicked() {
                                    action = Some(i as u8);
                                }
                            });
                        });
                    });
            }
        });
        ui.add_space(18.0);
        ui.vertical_centered(|ui| {
            if ui.link("Or start with an empty list and type channels in yourself").clicked() {
                action = Some(9);
            }
        });
        match action {
            Some(0) => self.page = Page::Finder,
            Some(2) => self.open_file(ui.ctx()),
            Some(3) => self.page = Page::Program,
            Some(9) => {
                self.rows.push(Row::new(Memory::default()));
                self.focus_row = Some(0);
            }
            _ => {}
        }
    }

    fn stock_menu(&mut self, ui: &mut egui::Ui) {
        for list in crate::stock::LISTS {
            if ui.button(list.title).on_hover_text(list.about).clicked() {
                let (added, skipped) = self.add_channels(list.channels());
                let extra = if skipped > 0 { format!(" ({skipped} were already in your list)") } else { String::new() };
                self.say(ui.ctx(), format!("Added {added} channels from \"{}\"{extra}.", list.title), true);
                self.page = Page::Channels;
                ui.close();
            }
        }
    }

    fn channel_toolbar(&mut self, ui: &mut egui::Ui) {
        let radio = self.radio();
        let count = self.rows.iter().filter(|r| r.mem.freq > 0).count();
        let selected = self.rows.iter().filter(|r| r.selected).count();
        ui.horizontal(|ui| {
            if ui.button(title("+  Add channel", 14.0).color(pal().accent)).clicked() {
                self.rows.push(Row::new(Memory::default()));
                self.focus_row = Some(self.rows.len() - 1);
                self.scroll_to = self.focus_row;
                self.dirty = true;
            }
            ui.menu_button("Ready-made lists  ⏷", |ui| self.stock_menu(ui));
            ui.separator();
            if ui
                .add_enabled(selected > 0, egui::Button::new(if selected > 0 { format!("Remove {selected}") } else { "Remove".into() }))
                .on_hover_text("Remove the ticked channels")
                .clicked()
            {
                self.rows.retain(|r| !r.selected);
                self.focus_row = None;
                self.dirty = true;
            }
            if ui.add_enabled(selected > 0, egui::Button::new("▲")).on_hover_text("Move ticked channels up").clicked() {
                self.move_selected(-1);
            }
            if ui.add_enabled(selected > 0, egui::Button::new("▼")).on_hover_text("Move ticked channels down").clicked() {
                self.move_selected(1);
            }
            if ui.button("Sort").on_hover_text("Put the list in frequency order").clicked() {
                self.rows.sort_by_key(|r| if r.mem.freq == 0 { u64::MAX } else { r.mem.freq });
                self.focus_row = None;
                self.dirty = true;
            }
            ui.toggle_value(&mut self.show_details, "More settings")
                .on_hover_text("Show the less common settings for the channel you clicked");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let over = count > radio.count;
                let text = format!("{count} of {} channels used", radio.count);
                ui.label(RichText::new(text).color(if over { pal().bad } else { pal().muted }));
                if over {
                    ui.label(RichText::new("⚠").color(pal().bad));
                }
            });
        });
    }

    fn move_selected(&mut self, dir: i32) {
        let n = self.rows.len();
        if dir < 0 {
            for i in 1..n {
                if self.rows[i].selected && !self.rows[i - 1].selected {
                    self.rows.swap(i, i - 1);
                }
            }
        } else {
            for i in (0..n.saturating_sub(1)).rev() {
                if self.rows[i].selected && !self.rows[i + 1].selected {
                    self.rows.swap(i, i + 1);
                }
            }
        }
        self.focus_row = None;
        self.dirty = true;
    }

    fn channel_table(&mut self, ui: &mut egui::Ui) {
        let radio = self.radio();
        let first = radio.first;
        let mut all = !self.rows.is_empty() && self.rows.iter().all(|r| r.selected);
        let mut changed = false;
        let mut focus = self.focus_row;
        let scroll_to = self.scroll_to.take();
        let rows = &mut self.rows;
        let row_h = 36.0;
        quiet_cells(ui);
        ui.spacing_mut().item_spacing.x = 6.0;
        let mut table = TableBuilder::new(ui)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(26.0))
            .column(Column::exact(34.0))
            .column(Column::exact(118.0))
            .column(Column::exact(86.0))
            .column(Column::exact(112.0))
            .column(Column::exact(58.0))
            .column(Column::exact(112.0))
            .column(Column::exact(76.0))
            .column(Column::exact(68.0))
            .column(Column::exact(68.0))
            .column(Column::remainder().at_least(70.0).clip(true))
            .column(Column::exact(26.0))
            .sense(egui::Sense::click());
        if let Some(r) = scroll_to {
            table = table.scroll_to_row(r, Some(egui::Align::Center));
        }
        table
            .header(26.0, |mut h| {
                h.col(|ui| {
                    if tick(ui, &mut all).on_hover_text("Tick or untick every channel").changed() {
                        for r in rows.iter_mut() {
                            r.selected = all;
                        }
                    }
                });
                let heads = [
                    ("#", "The channel number in the radio"),
                    ("Name", "What the radio shows for this channel"),
                    ("Frequency", "The frequency you listen on, in MHz"),
                    ("Shift", "Which way you transmit away from the listening frequency (repeaters)"),
                    ("Offset", "How far the transmit frequency is shifted, in MHz"),
                    ("Tone", "The tone or code the repeater needs"),
                    ("Tone value", "Tone in Hz, or the digital code"),
                    ("Width", "FM = wide, NFM = narrow"),
                    ("Power", "Transmit power"),
                    ("Notes", "Your own notes. They stay in the file and are not sent to the radio"),
                ];
                for (t, tip) in heads {
                    h.col(|ui| {
                        if t != "#" {
                            ui.add_space(7.0); // in line with the text in the cells
                        }
                        ui.label(title(t, 12.5).color(pal().muted)).on_hover_text(tip);
                    });
                }
                h.col(|_| {});
            })
            .body(|body| {
                body.rows(row_h, rows.len(), |mut tr| {
                    let i = tr.index();
                    let row = &mut rows[i];
                    tr.set_selected(focus == Some(i));
                    let mut touched = false;
                    tr.col(|ui| {
                        tick(ui, &mut row.selected);
                    });
                    tr.col(|ui| {
                        ui.label(muted(format!("{}", first + i)));
                    });
                    tr.col(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut row.mem.name).desired_width(f32::INFINITY).hint_text("Name").background_color(Color32::TRANSPARENT));
                        touched |= r.gained_focus();
                        changed |= r.changed();
                        if let Some(note) = radio.name_note(&row.mem.name) {
                            r.on_hover_text(format!("{}\n{note}", row.mem.name));
                        }
                    });
                    tr.col(|ui| {
                        let mut te = egui::TextEdit::singleline(&mut row.freq_text).desired_width(f32::INFINITY).hint_text("146.520").background_color(Color32::TRANSPARENT);
                        if row.freq_bad {
                            te = te.text_color(pal().bad);
                        }
                        let r = ui.add(te);
                        touched |= r.gained_focus();
                        if r.changed() {
                            changed = true;
                            match model::parse_freq(&row.freq_text) {
                                Ok(f) => {
                                    row.freq_bad = false;
                                    row.mem.freq = f;
                                }
                                Err(_) => row.freq_bad = true,
                            }
                        }
                        if r.gained_focus() {
                            row.freq_before = row.mem.freq;
                        }
                        if r.lost_focus() && !row.freq_bad && row.mem.freq > 0 {
                            // Fill in shift and offset from the band plan, but only
                            // when the frequency is new, so nothing already set is lost.
                            if row.mem.freq != row.freq_before {
                                row.freq_before = row.mem.freq;
                                let d = bandplan::defaults_for(row.mem.freq);
                                if matches!(row.mem.duplex.as_str(), "" | "+" | "-") {
                                    row.mem.duplex = d.duplex.to_string();
                                    if d.offset > 0 {
                                        row.mem.offset = d.offset;
                                    }
                                    row.offset_text = model::pretty_freq(row.mem.offset);
                                }
                                if let Some(step) = d.step {
                                    row.mem.tuning_step = step;
                                }
                                if let Some(mode) = d.mode {
                                    row.mem.mode = mode.into();
                                }
                            }
                            row.freq_text = model::pretty_freq(row.mem.freq);
                        }
                    });
                    tr.col(|ui| {
                        egui::ComboBox::from_id_salt(("dup", i))
                            .width(98.0)
                            .selected_text(duplex_label(&row.mem.duplex))
                            .show_ui(ui, |ui| {
                                for d in model::DUPLEXES {
                                    if ui.selectable_label(row.mem.duplex == *d, duplex_label(d)).clicked() {
                                        row.mem.duplex = d.to_string();
                                        changed = true;
                                    }
                                }
                            });
                    });
                    tr.col(|ui| {
                        let needs = matches!(row.mem.duplex.as_str(), "+" | "-" | "split");
                        if needs {
                            let r = ui.add(egui::TextEdit::singleline(&mut row.offset_text).desired_width(f32::INFINITY).background_color(Color32::TRANSPARENT));
                            touched |= r.gained_focus();
                            if r.changed() {
                                if let Ok(f) = model::parse_freq(&row.offset_text) {
                                    row.mem.offset = f;
                                    changed = true;
                                }
                            }
                            if r.lost_focus() {
                                row.offset_text = model::pretty_freq(row.mem.offset);
                            }
                        } else {
                            ui.add_space(7.0);
                            ui.label(muted("–"));
                        }
                    });
                    tr.col(|ui| {
                        egui::ComboBox::from_id_salt(("tm", i))
                            .width(112.0)
                            .selected_text(tone_kind_label(&row.mem.tmode))
                            .show_ui(ui, |ui| {
                                for (key, label, tip) in TONE_KINDS {
                                    if ui.selectable_label(row.mem.tmode == *key, *label).on_hover_text(*tip).clicked() {
                                        row.mem.tmode = key.to_string();
                                        changed = true;
                                    }
                                }
                            });
                    });
                    tr.col(|ui| match row.mem.tmode.as_str() {
                        "Tone" => changed |= tone_combo(ui, ("rt", i), &mut row.mem.rtone),
                        "TSQL" | "TSQL-R" => changed |= tone_combo(ui, ("ct", i), &mut row.mem.ctone),
                        "DTCS" | "DTCS-R" => changed |= dtcs_combo(ui, ("dc", i), &mut row.mem.dtcs),
                        "Cross" => {
                            ui.label(muted(&row.mem.cross_mode));
                        }
                        _ => {
                            ui.add_space(7.0);
                            ui.label(muted("–"));
                        }
                    });
                    tr.col(|ui| {
                        egui::ComboBox::from_id_salt(("md", i)).width(56.0).selected_text(row.mem.mode.clone()).show_ui(ui, |ui| {
                            for md in radio.modes {
                                if ui.selectable_label(row.mem.mode == *md, *md).clicked() {
                                    row.mem.mode = md.to_string();
                                    changed = true;
                                }
                            }
                        });
                    });
                    tr.col(|ui| {
                        let shown = radio.power_label(&row.mem.power);
                        egui::ComboBox::from_id_salt(("pw", i)).width(60.0).selected_text(shown).show_ui(ui, |ui| {
                            for (label, value) in radio.powers {
                                if ui.selectable_label(radio.power_label(&row.mem.power) == *label, *label).clicked() {
                                    row.mem.power = value.to_string();
                                    changed = true;
                                }
                            }
                        });
                    });
                    tr.col(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut row.mem.comment).desired_width(f32::INFINITY).background_color(Color32::TRANSPARENT));
                        touched |= r.gained_focus();
                        changed |= r.changed();
                        if !row.mem.comment.is_empty() {
                            r.on_hover_text(row.mem.comment.as_str());
                        }
                    });
                    tr.col(|ui| {
                        if row.mem.freq > 0 {
                            let issues = radio.check(&row.mem);
                            if !issues.is_empty() {
                                ui.label(RichText::new("⚠").color(pal().warn)).on_hover_text(issues.join("\n"));
                            }
                        }
                    });
                    if tr.response().clicked() || touched {
                        focus = Some(i);
                    }
                });
            });
        self.focus_row = focus;
        if changed {
            self.dirty = true;
        }
    }

    fn details_panel(&mut self, ui: &mut egui::Ui) {
        let Some(i) = self.focus_row else { return };
        let radio = self.radio();
        let first = radio.first;
        let mut changed = false;
        let row = &mut self.rows[i];
        card(ui, |ui| {
            ui.set_min_height(ui.available_height() - 30.0);
            let name = if row.mem.name.trim().is_empty() { format!("Channel {}", first + i) } else { row.mem.name.clone() };
            ui.label(title(name, 17.0));
            ui.label(muted("More settings for this channel"));
            ui.add_space(6.0);
            if row.mem.freq > 0 {
                let tx = match row.mem.tx_freq() {
                    Some(f) => format!("Transmits on {} MHz", model::pretty_freq(f)),
                    None => "Never transmits (listen only)".to_string(),
                };
                ui.label(format!("Listens on {} MHz", model::pretty_freq(row.mem.freq)));
                ui.label(tx);
                if let Some(note) = radio.name_note(&row.mem.name) {
                    ui.add(egui::Label::new(muted(note)).wrap());
                }
                for issue in radio.check(&row.mem) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("⚠").color(pal().warn));
                        ui.label(RichText::new(issue).color(pal().warn));
                    });
                }
            }
            ui.separator();
            egui::Grid::new("details_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label("Tone mode");
                egui::ComboBox::from_id_salt("d_tm").width(130.0).selected_text(if row.mem.tmode.is_empty() { "(none)" } else { row.mem.tmode.as_str() }).show_ui(ui, |ui| {
                    for t in model::TONE_MODES {
                        let label = if t.is_empty() { "(none)" } else { t };
                        if ui.selectable_label(row.mem.tmode == *t, label).clicked() {
                            row.mem.tmode = t.to_string();
                            changed = true;
                        }
                    }
                });
                ui.end_row();
                ui.label("Tone you send");
                changed |= tone_combo(ui, "d_rt", &mut row.mem.rtone);
                ui.end_row();
                ui.label("Tone you expect");
                changed |= tone_combo(ui, "d_ct", &mut row.mem.ctone);
                ui.end_row();
                ui.label("Code you send");
                changed |= dtcs_combo(ui, "d_dc", &mut row.mem.dtcs);
                ui.end_row();
                ui.label("Code you expect");
                changed |= dtcs_combo(ui, "d_rdc", &mut row.mem.rx_dtcs);
                ui.end_row();
                ui.label("Code polarity");
                egui::ComboBox::from_id_salt("d_pol").width(130.0).selected_text(row.mem.dtcs_polarity.clone()).show_ui(ui, |ui| {
                    for p in model::DTCS_POLARITIES {
                        if ui.selectable_label(row.mem.dtcs_polarity == *p, *p).clicked() {
                            row.mem.dtcs_polarity = p.to_string();
                            changed = true;
                        }
                    }
                });
                ui.end_row();
                ui.label("Mixed mode");
                egui::ComboBox::from_id_salt("d_cross").width(130.0).selected_text(row.mem.cross_mode.clone()).show_ui(ui, |ui| {
                    for c in model::CROSS_MODES {
                        if ui.selectable_label(row.mem.cross_mode == *c, *c).clicked() {
                            row.mem.cross_mode = c.to_string();
                            changed = true;
                        }
                    }
                });
                ui.end_row();
                ui.label("Tuning step");
                egui::ComboBox::from_id_salt("d_step").width(130.0).selected_text(format!("{} kHz", format_step(row.mem.tuning_step))).show_ui(ui, |ui| {
                    for s in TUNING_STEPS {
                        if ui.selectable_label(row.mem.tuning_step == *s, format!("{} kHz", format_step(*s))).clicked() {
                            row.mem.tuning_step = *s;
                            changed = true;
                        }
                    }
                });
                ui.end_row();
                ui.label("Scanning");
                let mut skip = row.mem.skip == "S";
                if ui.checkbox(&mut skip, "Skip when scanning").changed() {
                    row.mem.skip = if skip { "S".into() } else { String::new() };
                    changed = true;
                }
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.label(muted("\"Mixed\" in the Tone column uses the two tones or codes above, in the direction shown by Mixed mode.").size(12.0));
        });
        if changed {
            self.dirty = true;
        }
    }

    pub(super) fn open_file(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new().add_filter("Channel file", &["csv"]).set_title("Open a channel file").pick_file() else {
            return;
        };
        self.open_path(ctx, &path);
    }

    pub fn open_path(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        let path = path.to_path_buf();
        match model::load_csv(&path) {
            Ok(loaded) => {
                let n = loaded.channels.len();
                let replace = self.rows.iter().all(|r| r.mem.freq == 0);
                if replace {
                    self.rows.clear();
                }
                let (added, skipped) = self.add_channels(loaded.channels);
                if replace {
                    self.file_path = Some(path.clone());
                    self.dirty = false;
                }
                let mut msg = if replace { format!("Opened {n} channels.") } else { format!("Added {added} channels to your list ({skipped} were already there).") };
                if !loaded.problems.is_empty() {
                    msg.push_str(&format!(" {} lines couldn't be read and were left out.", loaded.problems.len()));
                }
                self.page = Page::Channels;
                self.say(ctx, msg, loaded.problems.is_empty());
            }
            Err(e) => self.say(ctx, e, false),
        }
    }

    pub(super) fn save_file(&mut self, ctx: &egui::Context) {
        let mut dlg = rfd::FileDialog::new().add_filter("Channel file", &["csv"]).set_title("Save your channel list");
        dlg = match &self.file_path {
            Some(p) => {
                let d = dlg.set_file_name(p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
                match p.parent() {
                    Some(dir) => d.set_directory(dir),
                    None => d,
                }
            }
            None => dlg.set_file_name("my-channels.csv"),
        };
        let Some(path) = dlg.save_file() else { return };
        let first = self.radio().first;
        match model::save_csv(&path, first, &self.memories()) {
            Ok(()) => {
                self.file_path = Some(path);
                self.dirty = false;
                self.say(ctx, "Saved. This file also opens in the CHIRP app.", true);
            }
            Err(e) => self.say(ctx, e, false),
        }
    }
}

fn tone_combo(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, tone: &mut u16) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).width(70.0).selected_text(format_tone(*tone)).show_ui(ui, |ui| {
        for t in TONES {
            if ui.selectable_label(*tone == *t, format_tone(*t)).clicked() {
                *tone = *t;
                changed = true;
            }
        }
    });
    changed
}

fn dtcs_combo(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, code: &mut u16) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).width(70.0).selected_text(format_dtcs(*code)).show_ui(ui, |ui| {
        for c in DTCS_CODES {
            if ui.selectable_label(*code == *c, format_dtcs(*c)).clicked() {
                *code = *c;
                changed = true;
            }
        }
    });
    changed
}

/// The icon at the top of each welcome card.
fn welcome_icon(ui: &mut egui::Ui, which: usize) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 10.0, pal().accent_soft);
    let icon = [Icon::Search, Icon::List, Icon::File, Icon::Radio][which.min(3)];
    draw_icon(ui.painter(), icon, rect.center(), 1.0, pal().accent);
}
