//! Talking to the radio: which models are known, what fits in them, and the
//! read / send jobs the "Program radio" step runs.

pub mod engine;
pub mod link;
pub mod support;
mod practice;
mod uv5r;

pub use link::{PortInfo, list_ports};

use crate::model::Memory;
use std::path::PathBuf;
use std::time::Duration;

pub struct Model {
    pub short: &'static str,
    pub label: &'static str,
    pub also: &'static str,
    /// Number of the first channel, and how many there are.
    pub first: usize,
    pub count: usize,
    pub modes: &'static [&'static str],
    /// (label, watts as written in channel files), strongest first; the
    /// position is the number the radio stores.
    pub powers: &'static [(&'static str, &'static str)],
    /// Greetings this model answers to.
    pub idents: &'static [[u8; 7]],
    /// Firmware names that belong to this model.
    pub firmware: &'static [&'static str],
    pub vhf: (u64, u64),
    pub uhf: (u64, u64),
    pub any_ascii: bool,
    /// Set for radios that use the original app's driver.
    pub driver: Option<Driver>,
}

pub struct Driver {
    pub id: String,
    /// Channels are changed one by one in the radio, not copied as a whole.
    pub live: bool,
    pub bands: Vec<(u64, u64)>,
    pub name_len: usize,
    pub characters: String,
    pub tone_modes: Vec<String>,
}

const M_291: [u8; 7] = [0x50, 0xBB, 0xFF, 0x20, 0x12, 0x07, 0x25];
const M_ORIG: [u8; 7] = [0x50, 0xBB, 0xFF, 0x01, 0x25, 0x98, 0x4D];
const M_A58: [u8; 7] = [0x50, 0xBB, 0xFF, 0x20, 0x14, 0x04, 0x13];
const M_UV82: [u8; 7] = [0x50, 0xBB, 0xFF, 0x20, 0x13, 0x01, 0x05];

const FM: &[&str] = &["FM", "NFM"];
const TWO: &[(&str, &str)] = &[("High", "4.0W"), ("Low", "1.0W")];
const THREE: &[(&str, &str)] = &[("High", "8.0W"), ("Med", "4.0W"), ("Low", "1.0W")];

pub static MODELS: &[Model] = &[
    Model {
        short: "UV-5R",
        label: "Baofeng UV-5R",
        also: "UV-5X, RT5, RT5R, RT5RV, UV-5R EX, A-5R, RH5R",
        first: 0,
        count: 128,
        modes: FM,
        powers: TWO,
        idents: &[M_291, M_ORIG],
        firmware: &["BFS", "BFB", "N5R-2", "N5R2", "N5RV", "BTS", "D5R2", "B5R2"],
        vhf: (130_000_000, 176_000_000),
        uhf: (400_000_000, 520_000_000),
        any_ascii: false,
        driver: None,
    },
    Model {
        short: "BF-F8HP",
        label: "Baofeng BF-F8HP (three power levels)",
        also: "UV-5XP, RT5 tri-power, GA-5S, UV-5R Pro, TD-UV5R TriPower",
        first: 0,
        count: 128,
        modes: FM,
        powers: THREE,
        idents: &[M_291, M_A58],
        firmware: &["BFP3V3 F", "N5R-3", "N5R3", "F5R3", "BFT", "N5RV"],
        vhf: (130_000_000, 180_000_000),
        uhf: (400_000_000, 521_000_000),
        any_ascii: false,
        driver: None,
    },
    Model {
        short: "UV-82",
        label: "Baofeng UV-82",
        also: "other UV-82 versions with two power levels",
        first: 0,
        count: 128,
        modes: FM,
        powers: TWO,
        idents: &[M_UV82],
        firmware: &["US2S2", "B82S", "BF82", "N82-2", "N822"],
        vhf: (130_000_000, 176_000_000),
        uhf: (400_000_000, 521_000_000),
        any_ascii: true,
        driver: None,
    },
    Model {
        short: "UV-82HP",
        label: "Baofeng UV-82HP (three power levels)",
        also: "UV-82 Pro",
        first: 0,
        count: 128,
        modes: FM,
        powers: THREE,
        idents: &[M_UV82],
        firmware: &["N82-3", "N823", "N5R2"],
        vhf: (136_000_000, 175_000_000),
        uhf: (400_000_000, 521_000_000),
        any_ascii: false,
        driver: None,
    },
];

/// The upper band of the 220 MHz versions.
pub const BAND_220: (u64, u64) = (220_000_000, 260_000_000);
pub const NAME_LEN: usize = 7;
/// A + or - shift has to be smaller than this.
const MAX_SHIFT: u64 = 70_000_000;
const PUNCT: &str = "!@#$%^&*()+-=[]:\";'<>?,./";

impl Model {
    /// Which of the radio's power levels a channel's power means: the closest
    /// in watts, or the strongest when nothing is set. Both sides are first
    /// rounded down to whole dBm, so 6 W counts as 5.0 W and 8 W as 7.9 W.
    pub fn power_index(&self, power: &str) -> usize {
        let p = power.trim();
        if let Some(i) = self.powers.iter().position(|(l, _)| l.eq_ignore_ascii_case(p)) {
            return i;
        }
        let Some(want) = watts(p).filter(|w| *w > 0.0) else { return 0 };
        let gap = |i: usize| (via_dbm(watts(self.powers[i].1).unwrap_or(1.0)) - via_dbm(want)).abs();
        (0..self.powers.len()).min_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap_or(0)
    }

    pub fn power_label(&self, power: &str) -> &'static str {
        self.powers.get(self.power_index(power)).map_or("–", |p| p.0)
    }

    pub fn name_len(&self) -> usize {
        self.driver.as_ref().map_or(NAME_LEN, |d| d.name_len)
    }

    /// The name as this radio can show it.
    pub fn fit_name(&self, name: &str) -> String {
        let shown: String = name
            .chars()
            .filter_map(|c| {
                let fits = |c: &char| match &self.driver {
                    Some(d) => d.characters.contains(*c),
                    None if self.any_ascii => (' '..='~').contains(c),
                    None => c.is_ascii_alphanumeric() || *c == ' ' || PUNCT.contains(*c),
                };
                // Radios without small letters show capitals.
                Some(c).filter(fits).or_else(|| Some(c.to_ascii_uppercase()).filter(fits))
            })
            .collect();
        shorten(shown.trim_end(), self.name_len())
    }

    /// What becomes of a name that doesn't fit, if this radio has names.
    pub fn name_note(&self, name: &str) -> Option<String> {
        let fitted = self.fit_name(name);
        (self.name_len() > 0 && fitted != name.trim_end())
            .then(|| format!("Your radio will show \"{fitted}\" ({} letters at most)", self.name_len()))
    }

    /// Why a channel can't go into the radio at all, if it can't.
    pub fn blocker(&self, m: &Memory, bands: &[(u64, u64)]) -> Option<String> {
        let inside = |f: u64| bands.iter().any(|(lo, hi)| f >= *lo && f < *hi);
        if !inside(m.freq) {
            return Some("This radio can't tune to this frequency, so the channel will be left out".into());
        }
        if m.tx_freq().is_some_and(|tx| !inside(tx)) {
            return Some("This radio can't transmit on the shifted frequency, so the channel will be left out".into());
        }
        let close_enough = self.driver.is_some() && m.mode == "NFM" && self.modes.contains(&"FM");
        if !self.modes.is_empty() && !self.modes.contains(&m.mode.as_str()) && !close_enough {
            return Some(format!("This radio doesn't have {} mode, so the channel will be left out", m.mode));
        }
        let no_tone = match &self.driver {
            Some(d) => !d.tone_modes.is_empty() && !d.tone_modes.contains(&m.tmode),
            None => m.tmode.ends_with("-R"),
        };
        if no_tone {
            return Some("This radio doesn't have this kind of tone, so the channel will be left out".into());
        }
        None
    }

    pub fn usual_bands(&self) -> Vec<(u64, u64)> {
        match &self.driver {
            Some(d) if d.bands.is_empty() => vec![(0, u64::MAX)],
            Some(d) => d.bands.clone(),
            None => vec![self.vhf, self.uhf],
        }
    }

    /// Things to tell the person about a channel before sending it.
    pub fn check(&self, m: &Memory) -> Vec<String> {
        let mut out: Vec<String> = self.blocker(m, &self.usual_bands()).into_iter().collect();
        if matches!(m.duplex.as_str(), "+" | "-") && !(1..MAX_SHIFT).contains(&m.offset) {
            out.push("The shift should be more than 0 and less than 70 MHz".into());
        }
        out
    }
}

/// Cut a name to `len` letters. A number at the end stays, so "Portland 12"
/// becomes "Portl12" and can still be told from "Portland 11".
pub fn shorten(name: &str, len: usize) -> String {
    if name.chars().count() <= len {
        return name.to_string();
    }
    if let Some((words, number)) = name.rsplit_once(' ')
        && !number.is_empty()
        && number.len() < len
        && number.bytes().all(|b| b.is_ascii_digit())
    {
        let start: String = words.chars().filter(|c| *c != ' ').take(len - number.len()).collect();
        return start + number;
    }
    name.chars().take(len).collect::<String>().trim_end().to_string()
}

fn watts(s: &str) -> Option<f64> {
    s.trim().trim_end_matches(['W', 'w']).trim().parse().ok()
}

/// Watts, after being stored as whole dBm and shown to one decimal.
fn via_dbm(watts: f64) -> f64 {
    let dbm = (10.0 * watts.log10() + 30.0).trunc();
    (10f64.powf(dbm / 10.0) / 100.0).round() / 10.0
}

pub struct ReadResult {
    pub channels: Vec<Memory>,
    pub backup: Option<PathBuf>,
    pub notes: Vec<String>,
    /// What this particular radio turned out to be able to do.
    pub refined: Option<&'static Model>,
}

pub struct WriteResult {
    pub written: usize,
    pub backup: Option<PathBuf>,
    pub notes: Vec<String>,
    /// What this particular radio turned out to be able to do.
    pub refined: Option<&'static Model>,
}

/// What to put in the radio.
pub enum Source {
    Channels(Vec<Memory>),
    SafetyCopy(PathBuf),
}

pub type Progress<'a> = &'a mut dyn FnMut(f32, &str);
/// Show the person something to do (title, text) and wait: true to go on.
pub type Ask<'a> = &'a mut dyn FnMut(&str, &str) -> bool;

/// The radio a job is for, and the original app when it needs that.
#[derive(Clone)]
pub struct Target {
    pub model: &'static Model,
    pub port: String,
    pub app: Option<PathBuf>,
}

const NO_APP: &str = "This radio needs its driver first. Press \"Change…\" beside the radio's name and get the drivers there.";

fn open(model: &'static Model, port: &str) -> Result<Box<dyn link::Link>, String> {
    if port == link::PRACTICE_PORT {
        return Ok(Box::new(practice::PracticeRadio::new(model)));
    }
    Ok(Box::new(link::SerialLink::open(port, uv5r::BAUD, Duration::from_millis(250))?))
}

pub fn backup_dir() -> PathBuf {
    crate::data_dir().join("Safety copies")
}

fn save_backup(model: &Model, practice: bool, image: &[u8]) -> Result<PathBuf, String> {
    let dir = backup_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make the safety copy folder: {e}"))?;
    let stamp = chrono::Local::now().format("%Y-%m-%d %H.%M.%S%.3f");
    let kind = if practice { "practice " } else { "" };
    let path = dir.join(format!("{kind}{} {stamp}.img", model.short));
    std::fs::write(&path, image).map_err(|e| format!("Couldn't save the safety copy: {e}"))?;
    Ok(path)
}

pub fn read_channels(target: &Target, progress: Progress, ask: Ask) -> Result<ReadResult, String> {
    let (model, port) = (target.model, target.port.as_str());
    if let Some(d) = &model.driver {
        return engine::read(target.app.as_deref().ok_or(NO_APP)?, model, d, port, progress, ask);
    }
    let mut link = open(model, port)?;
    let image = uv5r::download(link.as_mut(), model, progress)?;
    let backup = save_backup(model, port == link::PRACTICE_PORT, &image)?;
    let mut notes = Vec::new();
    if let Some(other) = uv5r::better_model(model, &image) {
        notes.push(format!("This looks like a {other}. Choose that model before sending anything to it."));
    }
    Ok(ReadResult { channels: uv5r::decode_all(model, &image), backup: Some(backup), notes, refined: None })
}

/// Read the radio, keep a safety copy, then replace only its channels.
pub fn write_channels(target: &Target, source: &Source, progress: Progress, ask: Ask) -> Result<WriteResult, String> {
    let (model, port) = (target.model, target.port.as_str());
    if let Some(d) = &model.driver {
        return engine::write(target.app.as_deref().ok_or(NO_APP)?, model, d, port, source, progress, ask);
    }
    let mut link = open(model, port)?;
    let before = uv5r::download(link.as_mut(), model, &mut |f, t| progress(f * 0.5, t))?;
    if let Some(other) = uv5r::better_model(model, &before) {
        return Err(format!("Nothing was sent. This looks like a {other}, not a {}. Choose that model and try again.", model.short));
    }
    let mut notes = Vec::new();
    let (after, written) = match source {
        Source::Channels(chans) => uv5r::build_image(model, &before, chans, &mut notes)?,
        Source::SafetyCopy(path) => {
            let copy = std::fs::read(path).map_err(|e| format!("Couldn't open the safety copy: {e}"))?;
            uv5r::image_from_copy(&before, &copy)?
        }
    };
    let backup = save_backup(model, port == link::PRACTICE_PORT, &before)?;
    uv5r::upload_channels(link.as_mut(), &after, &mut |f, t| progress(0.5 + f * 0.5, t)).map_err(|e| {
        format!("{e} The radio may now hold only part of the list. Check the cable and send again, or put the safety copy back.")
    })?;
    Ok(WriteResult { written, backup: Some(backup), notes, refined: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_levels() {
        let uv5r = &MODELS[0];
        assert_eq!(uv5r.power_label(""), "High");
        assert_eq!(uv5r.power_label("50W"), "High");
        assert_eq!(uv5r.power_label("0.5W"), "Low");
        assert_eq!(MODELS[1].power_label("4.0W"), "Med");
        // Halfway in watts, but not once stored as whole dBm.
        assert_eq!(MODELS[1].power_label("6.0W"), "Med");
        assert_eq!(MODELS[1].power_label("7W"), "High");
        assert_eq!([8.0, 6.0, 4.0, 1.0].map(via_dbm), [7.9, 5.0, 4.0, 1.0]);
    }

    #[test]
    fn short_names_keep_their_number() {
        for (name, len, want) in [
            ("Portland 12", 7, "Portl12"),
            ("Lake Oswego 2", 7, "LakeOs2"),
            ("Lake Oswego 2", 16, "Lake Oswego 2"),
            ("Gresham", 7, "Gresham"),
            ("Lake Oswego", 7, "Lake Os"),
            ("Lake Oswego", 5, "Lake"),
            ("A 12345678", 7, "A 12345"),
            ("Portland 2", 0, ""),
        ] {
            assert_eq!(shorten(name, len), want, "{name}");
        }
    }

    #[test]
    fn what_fits() {
        let r = &MODELS[0];
        let mut m = Memory { freq: 146_520_000, name: "Long name here".into(), ..Default::default() };
        assert!(r.name_note(&m.name).unwrap().contains("\"Long na\""));
        m.name.clear();
        assert!(r.name_note(&m.name).is_none());
        assert!(r.check(&m).is_empty());
        m.freq = 223_500_000;
        assert!(r.blocker(&m, &r.usual_bands()).is_some());
        assert!(r.blocker(&m, &[r.vhf, BAND_220]).is_none());
    }
}
