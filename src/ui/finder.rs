//! Step 1: find repeaters around a place and pick the ones to keep.

use super::*;
use crate::repeaters::{self, Found, Place, Query, Where};
use egui_extras::{Column, TableBuilder};

pub struct FinderState {
    pub near: String,
    pub use_coords: bool,
    pub lat: String,
    pub lon: String,
    pub dist: u32,
    pub miles: bool,
    pub bands: Vec<bool>,
    pub open_only: bool,
    pub fm_only: bool,
    pub results: Vec<(bool, Found)>,
    pub note: String,
    pub error: Option<String>,
    pub searched: bool,
    /// Places with the name that was typed; the first or chosen one is used.
    pub places: Vec<Place>,
    pub used: Option<Place>,
    /// For pictures: add the nearest ones as soon as they are found.
    pub add_found: bool,
}

const DISTANCES: &[u32] = &[10, 25, 50, 100, 200];

impl FinderState {
    pub fn new() -> Self {
        let saved = repeaters::load_prefs();
        FinderState {
            near: saved.near,
            use_coords: false,
            lat: String::new(),
            lon: String::new(),
            dist: 25,
            miles: saved.miles,
            bands: repeaters::BANDS.iter().map(|b| b.default_on).collect(),
            open_only: true,
            fm_only: true,
            results: Vec::new(),
            note: String::new(),
            error: None,
            searched: false,
            places: Vec::new(),
            used: None,
            add_found: false,
        }
    }

    pub fn load_demo(&mut self) {
        self.near = "Portland, OR".into();
        let place = |label: &str| Place { label: label.into(), lat: 0.0, lon: 0.0 };
        self.places = vec![place("Portland, Oregon, United States"), place("Portland, Maine, United States")];
        self.used = self.places.first().cloned();
        self.searched = true;
        self.note = "Example results (not looked up)".into();
        let demo = [
            ("W7EXA", 146_840_000u64, "-", 600_000u64, 1000u16, "Portland", 2.4),
            ("K7EXB", 147_040_000, "+", 600_000, 1000, "Portland", 5.1),
            ("W7EXC", 442_225_000, "+", 5_000_000, 1072, "Beaverton", 11.8),
            ("N7EXD", 145_230_000, "-", 600_000, 1462, "Gresham", 19.5),
            ("K7EXE", 444_400_000, "+", 5_000_000, 1000, "Vancouver", 14.2),
        ];
        for (call, f, d, off, tone, city, km) in demo {
            let mut m = Memory::default();
            m.name = city.into();
            m.freq = f;
            m.duplex = d.into();
            m.offset = off;
            m.tmode = "Tone".into();
            m.rtone = tone;
            m.comment = format!("{call} near {city} (open)");
            self.results.push((true, Found { mem: m, dist_km: km, site: city.into(), callsign: call.into(), access: "Open".into() }));
        }
    }

    pub fn on_result(&mut self, res: Result<repeaters::SearchResult, String>) {
        self.searched = true;
        match res {
            Ok(r) => {
                self.error = None;
                self.note = r.note;
                self.used = Some(r.used);
                if r.places.len() > 1 || !self.places.contains(&r.places[0]) {
                    self.places = r.places;
                }
                self.results = r.found.into_iter().map(|f| (false, f)).collect();
            }
            Err(e) => {
                self.error = Some(e);
                self.results.clear();
                self.note.clear();
            }
        }
    }
}

impl App {
    pub(super) fn finder_page(&mut self, ui: &mut egui::Ui) {
        page_head(ui, "Find repeaters", "Search around your town, tick the ones you want, and add them to your channels.", |_| {});
        egui::Panel::left("finder_form")
            .resizable(false)
            .exact_size(336.0)
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 12, top: 0, bottom: 0 }))
            .show(ui, |ui| {
                card(ui, |ui| {
                    ui.set_min_height(ui.available_height());
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().show(ui, |ui| self.finder_form(ui));
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| {
            card(ui, |ui| {
                ui.set_min_height(ui.available_height());
                self.finder_results(ui);
            });
        });
    }

    fn finder_form(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy.is_some();
        let f = &mut self.finder;
        ui.label(title("Where are you?", 17.0));
        ui.add_space(2.0);
        let mut enter = false;
        if !f.use_coords {
            ui.label(muted("Your town, or ZIP / postcode"));
            let r = ui.add(egui::TextEdit::singleline(&mut f.near).desired_width(290.0).hint_text("for example: Springfield, MO"));
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        } else {
            ui.label(muted("Your position"));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut f.lat).desired_width(134.0).hint_text("Latitude 45.52"));
                ui.add(egui::TextEdit::singleline(&mut f.lon).desired_width(134.0).hint_text("Longitude -122.68"));
            });
        }
        ui.checkbox(&mut f.use_coords, "I'll type map coordinates instead");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(muted("How far away, in"));
            ui.selectable_value(&mut f.miles, true, "miles");
            ui.selectable_value(&mut f.miles, false, "km");
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for d in DISTANCES {
                let label = d.to_string();
                ui.selectable_value(&mut f.dist, *d, label);
            }
        });
        ui.add_space(6.0);
        ui.separator();
        ui.label(title("What can your radio hear?", 17.0));
        ui.label(muted("Bands"));
        ui.horizontal_wrapped(|ui| {
            for (i, b) in repeaters::BANDS.iter().enumerate() {
                ui.checkbox(&mut f.bands[i], b.label).on_hover_text(b.tip);
            }
        });
        ui.checkbox(&mut f.open_only, "Only repeaters open to everyone");
        ui.checkbox(&mut f.fm_only, "Only ordinary FM voice")
            .on_hover_text("Leave out repeaters that only work with digital voice radios");
        ui.add_space(10.0);
        let clicked = ui
            .add_enabled_ui(!busy, |ui| ui.add_sized(
                [290.0, 38.0],
                egui::Button::new(title(if busy { "Searching…" } else { "Search" }, 15.0).color(Color32::WHITE))
                    .fill(pal().fill)
                    .stroke(egui::Stroke::NONE),
            ))
            .inner
            .clicked();
        ui.add_space(4.0);
        ui.add(egui::Label::new(muted("Looks up the town with Open-Meteo (GeoNames data) and repeaters in the open hearham.com listing. Volunteers keep it, so check with a local club if one doesn't answer.").size(12.0)).wrap());
        if (clicked || enter) && !busy {
            self.start_search(ui.ctx(), None);
        }
    }

    /// The search the screenshot option runs.
    pub(super) fn run_search(&mut self, ctx: &egui::Context) {
        if self.finder.near.is_empty() {
            self.finder.near = "Portland, OR".into();
        }
        self.start_search(ctx, None);
    }

    /// `chosen` is a place picked from the "Not the right one?" list.
    fn start_search(&mut self, ctx: &egui::Context, chosen: Option<Place>) {
        let f = &mut self.finder;
        let place = if let Some(p) = chosen {
            Ok(Where::Exact(p))
        } else if f.use_coords {
            match (f.lat.trim().parse::<f64>(), f.lon.trim().parse::<f64>()) {
                (Ok(lat), Ok(lon)) if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) => {
                    Ok(Where::Exact(Place { label: format!("{lat}, {lon}"), lat, lon }))
                }
                _ => Err("Those coordinates don't look right. Latitude is between -90 and 90, longitude between -180 and 180, for example 45.52 and -122.68."),
            }
        } else if f.near.trim().chars().count() < 2 {
            Err("Type your town or postcode first.")
        } else {
            Ok(Where::Named(f.near.trim().to_string()))
        };
        let place = match place {
            Ok(_) if !f.bands.iter().any(|b| *b) => Err("Tick at least one band."),
            p => p,
        };
        let place = match place {
            Ok(p) => p,
            Err(why) => {
                f.error = Some(why.into());
                f.searched = true;
                f.results.clear();
                return;
            }
        };
        let q = Query {
            place,
            dist_km: if f.miles { f.dist as f64 * 1.609344 } else { f.dist as f64 },
            bands: repeaters::BANDS.iter().enumerate().filter(|(i, _)| f.bands[*i]).map(|(_, b)| (b.lo, b.hi)).collect(),
            open_only: f.open_only,
            fm_only: f.fm_only,
        };
        repeaters::save_prefs(&repeaters::Prefs { near: f.near.trim().to_string(), miles: f.miles });
        f.error = None;
        self.busy = Some(Busy { kind: BusyKind::Search, fraction: 0.0, text: "Looking up repeaters…".into() });
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let ctx2 = ctx.clone();
            let mut progress = move |frac: f32, text: &str| {
                let _ = tx2.send(JobMsg::Progress(frac, text.to_string()));
                ctx2.request_repaint();
            };
            let res = repeaters::search(&q, &mut progress);
            let _ = tx.send(JobMsg::Found(res));
            ctx.request_repaint();
        });
    }

    fn place_line(&mut self, ui: &mut egui::Ui) {
        let Some(used) = self.finder.used.clone() else { return };
        let mut pick = None;
        ui.horizontal(|ui| {
            ui.label(muted("Around"));
            ui.label(title(&used.label, 14.0));
            if self.finder.places.len() > 1 {
                ui.add_enabled_ui(self.busy.is_none(), |ui| {
                    ui.menu_button("Not the right one?", |ui| {
                        for p in &self.finder.places {
                            if ui.selectable_label(*p == used, &p.label).clicked() {
                                pick = Some(p.clone());
                                ui.close();
                            }
                        }
                    });
                });
            }
        });
        if pick.is_some() {
            self.start_search(ui.ctx(), pick);
        }
    }

    fn finder_results(&mut self, ui: &mut egui::Ui) {
        let miles = self.finder.miles;
        if let Some(err) = self.finder.error.clone() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(title("That search didn't work", 20.0));
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(err).color(pal().bad)).wrap());
            });
            return;
        }
        if !self.finder.searched {
            ui.add_space(ui.available_height() * 0.22);
            ui.vertical_centered(|ui| {
                ui.label(title("Find the repeaters around you", 24.0));
                ui.add_space(4.0);
                ui.label(muted("A repeater is a station on a hill or tower that re-sends your signal so it reaches much further."));
                ui.label(muted("Type your town on the left and press Search. Then tick the ones you want and add them to your channels."));
            });
            return;
        }
        self.place_line(ui);
        if self.finder.results.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(title("No repeaters matched", 20.0));
                ui.label(muted("Try a bigger distance or more bands."));
                if !self.finder.note.is_empty() {
                    ui.label(muted(self.finder.note.clone()));
                }
            });
            return;
        }
        let total = self.finder.results.len();
        let ticked = self.finder.results.iter().filter(|(s, _)| *s).count();
        let mut add = false;
        ui.horizontal(|ui| {
            ui.label(title(format!("{total} repeaters found"), 17.0));
            if !self.finder.note.is_empty() {
                ui.label(muted(self.finder.note.clone()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if ticked > 0 { format!("Add {ticked} to my channels") } else { "Add to my channels".to_string() };
                if primary_button_enabled(ui, ticked > 0, &label).clicked() {
                    add = true;
                }
                if ui.button("Tick closest 20").clicked() {
                    for (i, (s, _)) in self.finder.results.iter_mut().enumerate() {
                        *s = i < 20;
                    }
                }
                if ui.button(if ticked == total { "Untick all" } else { "Tick all" }).clicked() {
                    let v = ticked != total;
                    for (s, _) in self.finder.results.iter_mut() {
                        *s = v;
                    }
                }
            });
        });
        ui.add_space(4.0);
        let results = &mut self.finder.results;
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.set_min_width(ui.available_width().max(600.0));
        TableBuilder::new(ui)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(26.0))
            .column(Column::remainder().at_least(110.0).clip(true))
            .column(Column::exact(68.0))
            .column(Column::exact(76.0))
            .column(Column::exact(56.0))
            .column(Column::exact(108.0))
            .column(Column::exact(64.0))
            .column(Column::exact(56.0).clip(true))
            .sense(egui::Sense::click())
            .header(26.0, |mut h| {
                h.col(|_| {});
                for t in ["Place", "Call sign", "Frequency", "Shift", "Tone", "Distance", "Access"] {
                    h.col(|ui| {
                        ui.label(title(t, 12.5).color(pal().muted));
                    });
                }
            })
            .body(|body| {
                body.rows(34.0, results.len(), |mut tr| {
                    let i = tr.index();
                    let (sel, f) = &mut results[i];
                    tr.set_selected(*sel);
                    tr.col(|ui| {
                        ui.checkbox(sel, "");
                    });
                    tr.col(|ui| {
                        ui.add(egui::Label::new(title(&f.site, 14.0)).truncate()).on_hover_text(&f.mem.comment);
                    });
                    tr.col(|ui| {
                        ui.label(muted(&f.callsign));
                    });
                    tr.col(|ui| {
                        ui.label(model::pretty_freq(f.mem.freq));
                    });
                    tr.col(|ui| {
                        let t = match f.mem.duplex.as_str() {
                            "+" => format!("+ {}", short_offset(f.mem.offset)),
                            "-" => format!("− {}", short_offset(f.mem.offset)),
                            "split" => "split".to_string(),
                            "off" => "listen only".to_string(),
                            _ => "none".to_string(),
                        };
                        ui.label(t);
                    });
                    tr.col(|ui| {
                        let t = match f.mem.tmode.as_str() {
                            "Tone" => format!("{} Hz", model::format_tone(f.mem.rtone)),
                            "TSQL" => format!("{} Hz both", model::format_tone(f.mem.ctone)),
                            "DTCS" => format!("code {}", model::format_dtcs(f.mem.dtcs)),
                            "Cross" => if f.mem.cross_mode.starts_with("Tone") { format!("{} Hz (mixed)", model::format_tone(f.mem.rtone)) } else { format!("code {}", model::format_dtcs(f.mem.dtcs)) },
                            _ => "none".to_string(),
                        };
                        ui.label(t);
                    });
                    tr.col(|ui| {
                        ui.label(if miles { format!("{:.1} mi", f.dist_km / 1.609344) } else { format!("{:.1} km", f.dist_km) });
                    });
                    tr.col(|ui| {
                        ui.label(muted(&f.access)).on_hover_text(&f.mem.comment);
                    });
                    if tr.response().clicked() {
                        *sel = !*sel;
                    }
                });
            });
        });
        if add {
            let picked: Vec<Memory> = self.finder.results.iter().filter(|(s, _)| *s).map(|(_, f)| f.mem.clone()).collect();
            let (added, skipped) = self.add_repeaters(picked);
            for (s, _) in self.finder.results.iter_mut() {
                *s = false;
            }
            let extra = if skipped > 0 { format!(" {skipped} were already in your list.") } else { String::new() };
            self.say(ui.ctx(), format!("Added {added} repeaters to your channels.{extra}"), true);
            self.page = Page::Channels;
            self.scroll_to = self.rows.len().checked_sub(1);
        }
    }
}

impl App {
    /// Add repeaters named after their place. Several in one place get numbers,
    /// also when the names only look the same after the radio has cut them.
    pub(super) fn add_repeaters(&mut self, picked: Vec<Memory>) -> (usize, usize) {
        let here = |m: &Memory| self.rows.iter().any(|r| r.mem.freq == m.freq && r.mem.comment == m.comment);
        let total = picked.len();
        let mut fresh: Vec<Memory> = picked.into_iter().filter(|m| !here(m)).collect();
        let known = total - fresh.len();
        let radio = self.radio();
        let taken: Vec<String> = self.rows.iter().map(|r| r.mem.name.clone()).collect();
        name_apart(&mut fresh, taken, |n| radio.fit_name(n));
        let (added, skipped) = self.add_channels(fresh);
        (added, known + skipped)
    }
}

fn name_apart(fresh: &mut [Memory], mut taken: Vec<String>, fit: impl Fn(&str) -> String) {
    let places: Vec<String> = fresh.iter().map(|m| m.name.clone()).collect();
    for (m, place) in fresh.iter_mut().zip(&places) {
        let clash = |name: &str, taken: &[String]| {
            let short = fit(name);
            taken.iter().any(|t| t.eq_ignore_ascii_case(name) || (!short.is_empty() && fit(t).eq_ignore_ascii_case(&short)))
        };
        let alone = places.iter().filter(|p| *p == place).count() == 1;
        if !alone || clash(place, &taken) {
            let from = if taken.iter().any(|t| t.eq_ignore_ascii_case(place)) { 2 } else { 1 };
            let numbered = (from..1000).map(|n| format!("{place} {n}")).find(|name| !clash(name, &taken));
            m.name = numbered.unwrap_or_else(|| place.clone());
        }
        taken.push(m.name.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(names: &[&str], taken: &[&str]) -> Vec<String> {
        let mut list: Vec<Memory> = names.iter().map(|n| Memory { name: n.to_string(), ..Default::default() }).collect();
        name_apart(&mut list, taken.iter().map(|t| t.to_string()).collect(), |n| radio::shorten(n, 7));
        list.into_iter().map(|m| m.name).collect()
    }

    #[test]
    fn every_channel_gets_its_own_name() {
        assert_eq!(named(&["Portland", "Gresham", "Portland"], &[]), ["Portland 1", "Gresham", "Portland 2"]);
        assert_eq!(named(&["Portland"], &["Portland"]), ["Portland 2"]);
        assert_eq!(named(&["Portland"], &["Portland 1", "Portland 2"]), ["Portland"]);
        // The same seven letters on the radio.
        assert_eq!(named(&["Vancouver", "Vancouver-LARCH"], &[]), ["Vancouver", "Vancouver-LARCH 1"]);
        let many = named(&["Portland"; 120], &[]);
        let short: std::collections::HashSet<String> = many.iter().map(|n| radio::shorten(n, 7)).collect();
        assert_eq!(short.len(), 120);
    }
}

fn short_offset(hz: u64) -> String {
    let mhz = hz as f64 / 1e6;
    if (mhz * 10.0).fract().abs() < 1e-9 { format!("{mhz:.1}") } else { format!("{mhz}") }
}
