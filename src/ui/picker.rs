//! Choosing the radio: a search box over every model that can be programmed.

use super::*;
use crate::radio::{Model, engine};
use serde_json::{Value, json};

enum Radios {
    Loading,
    Ready(Vec<engine::Entry>),
    /// Only the built-in ones, and why.
    Few(String),
}

pub struct Picker {
    open: bool,
    just_opened: bool,
    query: String,
    radios: Radios,
    app: Option<PathBuf>,
    /// Name of the radio to select once the list is there.
    want: Option<String>,
    remember: bool,
    /// Light or dark; kept in the same small file.
    pub look: Look,
}

fn memo_path() -> PathBuf {
    crate::data_dir().join("choices.json")
}

/// "uv 82hp" finds "Baofeng UV-82HP": every word, ignoring case and dashes.
fn matches(name: &str, query: &str) -> bool {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let name = plain(name);
    query.split_whitespace().all(|w| name.contains(&plain(w)))
}

impl Picker {
    pub fn new(remember: bool, want: Option<String>) -> Self {
        let memo: Value = std::fs::read(memo_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let kept = |k: &str| memo[k].as_str().map(str::to_string);
        Picker {
            open: false,
            just_opened: false,
            query: String::new(),
            radios: Radios::Loading,
            app: engine::find_app(kept("app").map(PathBuf::from).as_deref()),
            want: want.or_else(|| kept("radio")),
            look: Look::named(&kept("look").unwrap_or_default()),
            remember,
        }
    }

    pub fn show(&mut self) {
        self.open = true;
        self.just_opened = true;
        self.query.clear();
    }

    pub fn loading(&self) -> bool {
        matches!(self.radios, Radios::Loading)
    }

    pub fn app(&self) -> Option<PathBuf> {
        self.app.clone()
    }

    pub fn save(&self, model: &Model) {
        if self.remember {
            let _ = std::fs::create_dir_all(crate::data_dir());
            let _ = std::fs::write(memo_path(), json!({"radio": model.label, "app": self.app, "look": self.look.name()}).to_string());
        }
    }
}

impl App {
    /// Ask the original app, if it's here, which radios it knows.
    pub(super) fn load_radios(&mut self, ctx: &egui::Context) {
        let Some(app) = self.picker.app.clone() else {
            self.on_radios(Err("Hundreds of other radios can be programmed when the free CHIRP app is on this computer too.".into()));
            return;
        };
        self.picker.radios = Radios::Loading;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(JobMsg::Radios(engine::list(&app)));
            ctx.request_repaint();
        });
    }

    pub(super) fn on_radios(&mut self, res: Result<Vec<engine::Entry>, String>) {
        self.picker.radios = match res {
            Ok(list) => Radios::Ready(list),
            Err(why) => Radios::Few(why),
        };
        if let Some(want) = self.picker.want.take() {
            if let Some(m) = radio::MODELS.iter().find(|m| m.label == want) {
                self.model = m;
            } else if let Radios::Ready(list) = &self.picker.radios
                && let Some(e) = list.iter().find(|e| e.name == want)
            {
                self.model = engine::model(e);
            }
        }
    }

    pub(super) fn picker_window(&mut self, ctx: &egui::Context) {
        if !self.picker.open {
            return;
        }
        let mut chosen: Option<&'static Model> = None;
        let mut find = false;
        let p = &mut self.picker;
        let modal = modal(ctx, "picker").show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(title("Which radio do you have?", 18.0));
            let search = ui.add(egui::TextEdit::singleline(&mut p.query).hint_text("Type the maker or model, like \"Yaesu FT-60\"").desired_width(f32::INFINITY));
            if std::mem::take(&mut p.just_opened) {
                search.request_focus();
            }
            let built_in: Vec<&'static Model> =
                radio::MODELS.iter().filter(|m| matches(m.label, &p.query) || (!p.query.trim().is_empty() && matches(m.also, &p.query))).collect();
            let others: Vec<&engine::Entry> = match &p.radios {
                Radios::Ready(list) => list.iter().filter(|e| matches(&e.name, &p.query)).collect(),
                _ => vec![],
            };
            let total = built_in.len() + others.len();
            ui.label(muted(match (&p.radios, total) {
                (Radios::Loading, _) => "Looking up the other radios…".to_string(),
                (_, 0) => "No radio matches. Try only the number, like \"60\".".to_string(),
                (_, 1) => "1 radio".to_string(),
                (_, n) => format!("{n} radios"),
            }));
            egui::ScrollArea::vertical().max_height(360.0).min_scrolled_height(360.0).auto_shrink([false, true]).show_rows(ui, 28.0, total, |ui, rows| {
                for i in rows {
                    let name = if i < built_in.len() { built_in[i].label } else { &others[i - built_in.len()].name };
                    let row = egui::Button::selectable(self.model.label == name, name).min_size(egui::vec2(ui.available_width(), 28.0));
                    if ui.add(row).clicked() {
                        chosen = Some(if i < built_in.len() { built_in[i] } else { engine::model(others[i - built_in.len()]) });
                    }
                }
            });
            if let Radios::Few(why) = &p.radios {
                ui.separator();
                ui.add(egui::Label::new(RichText::new(why).color(pal().warn)).wrap());
                find = ui.button("It is installed, find it…").clicked();
            }
            ui.add_space(6.0);
            ui.button("Cancel").clicked()
        });
        if modal.inner || modal.should_close() {
            self.picker.open = false;
        }
        if let Some(m) = chosen {
            self.model = m;
            self.picker.open = false;
            self.picker.save(m);
        }
        if find && let Some(path) = rfd::FileDialog::new().set_title("Choose the CHIRP app").set_directory("/Applications").pick_file() {
            self.picker.app = engine::find_app(Some(&path));
            self.load_radios(ctx);
            self.picker.save(self.model);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn search() {
        assert!(matches("Baofeng UV-82HP", "uv82 bao"));
        assert!(matches("Yaesu FT-60", "ft60"));
        assert!(matches("Yaesu FT-60", ""));
        assert!(!matches("Yaesu FT-60", "icom"));
    }
}
