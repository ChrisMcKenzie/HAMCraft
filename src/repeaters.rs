//! Finding repeaters around a place.
//!
//! Places are looked up with Open-Meteo's place search and repeaters come from
//! the open HearHam listing, which is kept on this computer for 30 days.
//! Rules (distance, bands, tones, caching): app/MECHANICS.md, "Repeaters".

use crate::{bandplan, data_dir};
use crate::model::{DTCS_CODES, Memory, TONES};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::Read;
use std::time::{Duration, SystemTime};

const LIST_URL: &str = "https://hearham.com/api/repeaters/v1";
const PLACE_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
const KEEP: Duration = Duration::from_secs(30 * 24 * 3600);
const EARTH_KM: f64 = 6371.0;
/// Listing size to expect, only for the progress bar.
const USUAL_BYTES: f32 = 10_400_000.0;
const MAX_BYTES: u64 = 80_000_000;

pub struct Band {
    pub label: &'static str,
    pub tip: &'static str,
    pub lo: u64,
    pub hi: u64,
    pub default_on: bool,
}

const fn band(label: &'static str, tip: &'static str, lo: u64, hi: u64, default_on: bool) -> Band {
    Band { label, tip, lo, hi, default_on }
}

pub const BANDS: &[Band] = &[
    band("2 m", "144-148 MHz. Nearly every handheld has it", 144_000_000, 148_000_000, true),
    band("70 cm", "420-450 MHz. Most handhelds have it", 420_000_000, 450_000_000, true),
    band("1.25 m", "222-225 MHz. Only some radios", 222_000_000, 225_000_000, false),
    band("6 m", "50-54 MHz. Mostly mobile and base radios", 50_000_000, 54_000_000, false),
    band("10 m", "28-29.7 MHz. Mostly base radios", 28_000_000, 29_700_000, false),
    band("33 cm", "902-928 MHz. Few radios", 902_000_000, 928_000_000, false),
    band("23 cm", "1240-1300 MHz. Few radios", 1_240_000_000, 1_300_000_000, false),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub label: String,
    pub lat: f64,
    pub lon: f64,
}

pub enum Where {
    /// A town, "town, state" or postcode as typed.
    Named(String),
    Exact(Place),
}

pub struct Query {
    pub place: Where,
    pub dist_km: f64,
    pub bands: Vec<(u64, u64)>,
    pub open_only: bool,
    pub fm_only: bool,
}

pub struct Found {
    pub mem: Memory,
    pub dist_km: f64,
    /// The town or site, short enough to name a channel after.
    pub site: String,
    pub callsign: String,
    pub access: String,
}

pub struct SearchResult {
    pub found: Vec<Found>,
    pub note: String,
    /// The place used, first, then others with that name.
    pub places: Vec<Place>,
    pub used: Place,
}

// ---- remembered choices -----------------------------------------------------

pub struct Prefs {
    pub near: String,
    pub miles: bool,
}

pub fn load_prefs() -> Prefs {
    let v: Value = std::fs::read(data_dir().join("search.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    Prefs { near: v["near"].as_str().unwrap_or_default().to_string(), miles: v["miles"].as_bool().unwrap_or(true) }
}

pub fn save_prefs(p: &Prefs) {
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(data_dir().join("search.json"), json!({ "near": p.near, "miles": p.miles }).to_string());
}

// ---- the two lookups --------------------------------------------------------

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(180))).user_agent("radio-channel-list/0.1").build().into()
}

fn find_places(text: &str) -> Result<Vec<Place>, String> {
    let mut resp = agent()
        .get(PLACE_URL)
        .query("name", text)
        .query("count", "10")
        .query("language", "en")
        .call()
        .map_err(|_| "Couldn't look up that place. Check your internet connection, or type map coordinates instead.".to_string())?;
    let body = resp.body_mut().read_to_string().map_err(|e| format!("Couldn't look up that place: {e}"))?;
    let v: Value = serde_json::from_str(&body).map_err(|e| format!("The place lookup sent something unreadable: {e}"))?;
    let places = parse_places(&v);
    if places.is_empty() {
        return Err(format!("Couldn't find a place called \"{text}\". Check the spelling, add the state or country, or use a postcode."));
    }
    Ok(places)
}

fn parse_places(v: &Value) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    for r in v["results"].as_array().into_iter().flatten() {
        let (Some(lat), Some(lon), Some(name)) = (r["latitude"].as_f64(), r["longitude"].as_f64(), r["name"].as_str()) else { continue };
        let mut parts = vec![name];
        for k in ["admin1", "country"] {
            if let Some(s) = r[k].as_str() {
                if !parts.contains(&s) {
                    parts.push(s);
                }
            }
        }
        let label = parts.join(", ");
        if !out.iter().any(|p| p.label == label) {
            out.push(Place { label, lat, lon });
        }
    }
    out
}

/// The listing, and a note when an old copy had to do.
fn listing(progress: &mut dyn FnMut(f32, &str)) -> Result<(Vec<Value>, Option<String>), String> {
    let file = data_dir().join("repeaters.json");
    let read = || -> Option<Vec<Value>> { serde_json::from_slice(&std::fs::read(&file).ok()?).ok() };
    let age = std::fs::metadata(&file).and_then(|m| m.modified()).ok().map(|t| SystemTime::now().duration_since(t).unwrap_or_default());
    if age.is_some_and(|a| a < KEEP) {
        progress(0.6, "Reading the repeater listing…");
        if let Some(list) = read() {
            return Ok((list, None));
        }
    }
    match download(progress) {
        Ok(bytes) => {
            let list: Vec<Value> = serde_json::from_slice(&bytes).map_err(|_| "The repeater listing arrived damaged. Try again.".to_string())?;
            if list.is_empty() {
                return Err("The repeater listing is empty right now. Try again later.".into());
            }
            let part = file.with_extension("part");
            let saved = std::fs::create_dir_all(data_dir()).and_then(|_| std::fs::write(&part, &bytes)).and_then(|_| std::fs::rename(&part, &file));
            Ok((list, saved.err().map(|_| "The listing couldn't be kept for next time.".into())))
        }
        Err(e) => match (read(), age) {
            (Some(list), Some(age)) => {
                Ok((list, Some(format!("No connection, so this is the copy from {} days ago.", age.as_secs() / 86_400))))
            }
            _ => Err(e),
        },
    }
}

fn download(progress: &mut dyn FnMut(f32, &str)) -> Result<Vec<u8>, String> {
    let text = "Getting the repeater listing (first time only, about 10 MB)…";
    progress(0.1, text);
    let fail = |e: String| format!("Couldn't get the repeater listing. Check your internet connection and try again. ({e})");
    let mut resp = agent().get(LIST_URL).call().map_err(|e| fail(e.to_string()))?;
    let mut reader = resp.body_mut().with_config().limit(MAX_BYTES).reader();
    let mut bytes = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| fail(e.to_string()))?;
        if n == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&buf[..n]);
        progress((0.1 + 0.8 * bytes.len() as f32 / USUAL_BYTES).min(0.9), text);
    }
}

pub fn search(q: &Query, progress: &mut dyn FnMut(f32, &str)) -> Result<SearchResult, String> {
    progress(0.02, "Looking up the place…");
    let places = match &q.place {
        Where::Named(text) => find_places(text)?,
        Where::Exact(p) => vec![p.clone()],
    };
    let used = places[0].clone();
    let (list, warning) = listing(progress)?;
    progress(0.95, "Measuring distances…");
    Ok(SearchResult { found: pick(&list, q, &used), note: warning.unwrap_or_default(), places, used })
}

// ---- choosing and converting -------------------------------------------------

pub fn distance_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (a1, a2) = (lat1.to_radians(), lat2.to_radians());
    let half_lat = (a2 - a1) / 2.0;
    let half_lon = (lon2 - lon1).to_radians() / 2.0;
    let h = half_lat.sin().powi(2) + a1.cos() * a2.cos() * half_lon.sin().powi(2);
    2.0 * EARTH_KM * h.sqrt().min(1.0).asin()
}

fn pick(list: &[Value], q: &Query, here: &Place) -> Vec<Found> {
    let mut seen = HashSet::new();
    let mut out: Vec<Found> = list
        .iter()
        .filter_map(|r| {
            let (lat, lon) = (r["latitude"].as_f64()?, r["longitude"].as_f64()?);
            if (lat == 0.0 && lon == 0.0) || r["operational"].as_i64() == Some(0) {
                return None;
            }
            let dist_km = distance_km(here.lat, here.lon, lat, lon);
            if dist_km > q.dist_km {
                return None;
            }
            let f = convert(r, dist_km)?;
            let in_band = q.bands.iter().any(|(lo, hi)| f.mem.freq > *lo && f.mem.freq < *hi);
            let voice = !q.fm_only || matches!(f.mem.mode.as_str(), "FM" | "NFM");
            (in_band && voice && (!q.open_only || f.access == "Open")).then_some(f)
        })
        .collect();
    out.sort_by(|a, b| a.dist_km.total_cmp(&b.dist_km));
    // The listing gathers several directories, so some stations appear twice.
    out.retain(|f| seen.insert((f.callsign.clone(), f.mem.freq, f.mem.mode.clone())));
    out
}

fn convert(r: &Value, dist_km: f64) -> Option<Found> {
    let freq = r["frequency"].as_u64().filter(|f| *f > 0)?;
    let callsign = r["callsign"].as_str().unwrap_or_default().trim().to_uppercase();
    let city = r["city"].as_str().unwrap_or_default().trim().to_string();
    let town = site_name(&city).unwrap_or_else(|| callsign.clone());
    let site = landmark(r["description"].as_str().unwrap_or_default(), &town).unwrap_or(town);
    let mut m = Memory { name: site.clone(), freq, offset: 0, ..Default::default() };

    let shift = r["offset"].as_i64().unwrap_or(0);
    if shift != 0 {
        let tx = freq as i64 + shift;
        if tx <= 0 {
            return None;
        }
        if shift.unsigned_abs() > 70_000_000 {
            m.duplex = "split".into();
            m.offset = tx as u64;
        } else {
            m.duplex = if shift < 0 { "-" } else { "+" }.into();
            m.offset = shift.unsigned_abs();
        }
    }

    let send = parse_tone(r["encode"].as_str().unwrap_or_default());
    let hear = parse_tone(r["decode"].as_str().unwrap_or_default());
    // When only one is listed, it is the one the repeater wants to hear.
    let (send, hear) = if send == Access::None { (hear, Access::None) } else { (send, hear) };
    set_tones(&mut m, send, hear);

    let listed = r["mode"].as_str().unwrap_or_default().trim();
    m.mode = if listed.contains("NFM") {
        "NFM".into()
    } else if listed.contains("FM") {
        "FM".into()
    } else if listed.replace('-', "").eq_ignore_ascii_case("dstar") {
        "DV".into()
    } else {
        listed.to_string()
    };
    m.tuning_step = bandplan::required_step(freq).unwrap_or(500);

    let restriction = r["restriction"].as_str().unwrap_or_default().trim().to_lowercase();
    let access = match restriction.as_str() {
        "" => "Open",
        s if s.starts_with("emergency") => "Emergency only",
        s if s.starts_with("private") => "Private",
        _ => "Closed",
    };
    m.comment = format!("{callsign} near {city} ({})", access.to_lowercase());
    Some(Found { mem: m, dist_km, site, callsign, access: access.into() })
}

/// The part of a listed location that people would call the place:
/// "PORTLAND, OR USA" is "Portland", "Chicago (Simplex), IL" is "Chicago".
fn site_name(city: &str) -> Option<String> {
    let parts: Vec<&str> = city.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    let mut part = *parts.first()?;
    if parts.len() > 2 && part.ends_with(" County") && parts[1].len() > 2 {
        part = parts[1];
    }
    for stop in ["(", "/", "#", "--", " - "] {
        part = part.split(stop).next().unwrap_or_default();
    }
    // Node numbers, bands and network names are not part of the place.
    let extra = |w: &&str| !w.contains(|c: char| c.is_ascii_digit()) && !["IRLP", "ALLSTAR", "ECHOLINK"].iter().any(|n| w.to_uppercase().contains(n));
    let mut name = part.split_whitespace().filter(extra).collect::<Vec<_>>().join(" ");
    if !(name.contains(char::is_lowercase) && name.contains(char::is_uppercase)) {
        let mut start = true;
        name = name
            .chars()
            .map(|c| {
                let c = if start { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() };
                start = !c.is_alphanumeric() && c != '\'';
                c
            })
            .collect();
    }
    (name.chars().filter(|c| c.is_alphabetic()).count() > 2).then_some(name)
}

const LANDMARKS: &[&str] = &[
    "mt", "mount", "mountain", "mountains", "mtn", "peak", "pk", "hill", "hills", "butte", "ridge", "crest", "heights", "tower", "knob",
    "mesa", "canyon", "bluff", "summit", "rock", "lookout", "hospital", "building", "capitol", "airport", "dome", "pass", "gap", "observatory",
];
/// Words that show a remark is about something else than the site.
const NOT_A_PLACE: &[&str] = &["link", "linked", "links", "node", "network", "sponsor", "contact", "coverage", "covering", "open", "closed", "from", "via", "portable"];

/// Where the repeater stands, when the listing's remark begins with that:
/// "Council Crest.", "Oakridge, Wolf Mountain repeater", "Repeater at Mt Cann".
fn landmark(about: &str, town: &str) -> Option<String> {
    let line = about.lines().map(str::trim).find(|l| !l.is_empty())?;
    let sentence = [". ", "; ", ": "].iter().fold(line, |s, stop| s.split(stop).next().unwrap_or(s));
    if sentence.contains("http") {
        return None;
    }
    sentence.trim_end_matches('.').split(',').find_map(|part| {
        let mut part = part.trim();
        for stop in ["(", "/", "--", " - "] {
            part = part.split(stop).next().unwrap_or_default().trim();
        }
        let words: Vec<&str> = part.split_whitespace().filter(|w| !matches!(*w, "UHF" | "VHF")).collect();
        let is = |w: &str, what: &str| w.eq_ignore_ascii_case(what);
        let at = words.windows(2).position(|w| is(w[0], "repeater") && is(w[1], "at"));
        let words = match at {
            Some(i) => &words[i + 2..],
            None if words.last().is_some_and(|w| is(w, "repeater")) => &words[..words.len() - 1],
            None => &words[..],
        };
        let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.trim_matches('.').to_lowercase().as_str()));
        let name = words.join(" ");
        let good = (1..=4).contains(&words.len())
            && (4..=24).contains(&name.chars().count())
            && name.starts_with(char::is_uppercase)
            && !name.contains(|c: char| c.is_ascii_digit())
            && !has(NOT_A_PLACE)
            && (at.is_some() || (words.len() > 1 && has(LANDMARKS)))
            && !name.eq_ignore_ascii_case(town);
        good.then_some(name)
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Access {
    None,
    Ctcss(u16),
    Dtcs(u16),
}

/// Listings write tones many ways: "100.0", "D023", "DCS 411N",
/// "NAC293/123.0". Digital-voice markers such as "CC1" are not tones.
fn parse_tone(text: &str) -> Access {
    for part in text.split('/') {
        let p = part.trim().trim_end_matches('*').to_uppercase();
        if let Ok(v) = p.parse::<f64>() {
            let t = (v * 10.0).round() as u16;
            if TONES.contains(&t) {
                return Access::Ctcss(t);
            }
        }
        let digits = ["DCS", "DPL", "D"].iter().find_map(|k| p.strip_prefix(k));
        if let Some(code) = digits.and_then(|d| d.trim().trim_end_matches('N').parse::<u16>().ok()) {
            if DTCS_CODES.contains(&code) {
                return Access::Dtcs(code);
            }
        }
    }
    Access::None
}

fn set_tones(m: &mut Memory, send: Access, hear: Access) {
    match send {
        Access::Ctcss(t) => m.rtone = t,
        Access::Dtcs(c) => m.dtcs = c,
        Access::None => {}
    }
    match hear {
        Access::Ctcss(t) => m.ctone = t,
        Access::Dtcs(c) => m.rx_dtcs = c,
        Access::None => {}
    }
    let cross = match (send, hear) {
        (Access::None, _) => return,
        (Access::Ctcss(_), Access::None) => return m.tmode = "Tone".into(),
        (a, b) if a == b => return m.tmode = if matches!(a, Access::Ctcss(_)) { "TSQL" } else { "DTCS" }.into(),
        (Access::Ctcss(_), Access::Ctcss(_)) => "Tone->Tone",
        (Access::Ctcss(_), Access::Dtcs(_)) => "Tone->DTCS",
        (Access::Dtcs(_), Access::Ctcss(_)) => "DTCS->Tone",
        (Access::Dtcs(_), Access::Dtcs(_)) => "DTCS->DTCS",
        (Access::Dtcs(_), Access::None) => "DTCS->",
    };
    m.tmode = "Cross".into();
    m.cross_mode = cross.into();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_spellings() {
        for (t, want) in [
            ("100.0", Access::Ctcss(1000)),
            (" 110.9", Access::Ctcss(1109)),
            ("151.4*", Access::Ctcss(1514)),
            ("NAC293/123.0", Access::Ctcss(1230)),
            ("D023", Access::Dtcs(23)),
            ("DPL 411", Access::Dtcs(411)),
            ("DCS411N", Access::Dtcs(411)),
            ("CC1", Access::None),
            ("0.00", Access::None),
            ("", Access::None),
        ] {
            assert_eq!(parse_tone(t), want, "{t}");
        }
    }

    #[test]
    fn places_as_names() {
        for (city, want) in [
            ("Portland, OR USA", Some("Portland")),
            ("PORTLAND, OR USA", Some("Portland")),
            ("Lake Oswego,, OR USA", Some("Lake Oswego")),
            ("Chicago (Simplex), IL USA", Some("Chicago")),
            ("Cook County, Chicago, IL", Some("Chicago")),
            ("George County, Florida", Some("George County")),
            ("Tiffin / EchoIRLP #797685, OH USA", Some("Tiffin")),
            ("Downers Grove EchoIRLP #510580, IL USA", Some("Downers Grove")),
            ("Vancouver-LARCH--OPEN USE, Washington", Some("Vancouver-LARCH")),
            ("Barnsley 70cm, 1YN England", Some("Barnsley")),
            ("", None),
            ("OR", None),
        ] {
            assert_eq!(site_name(city).as_deref(), want, "{city}");
        }
    }

    #[test]
    fn landmarks_as_names() {
        for (about, town, want) in [
            ("Council Crest.", "Portland", Some("Council Crest")),
            ("KGW Tower, Portland OR. Elevation 2000", "Portland", Some("KGW Tower")),
            ("Oakridge, Wolf Mountain repeater. Used as an ARES/RACES repeater.", "Oakridge", Some("Wolf Mountain")),
            ("John's peak repeater. Used by local ham radio club: https://x.example", "Central Point", Some("John's peak")),
            ("Repeater at Terrey Hills. Elevation 150m.", "Sydney", Some("Terrey Hills")),
            ("40 watt repeater at Snug Tiers. Data for Australia", "Channel", Some("Snug Tiers")),
            ("Repeater at portable. Data for Australia", "Anywhere", None),
            ("Linked to Eagle Butte & Mt.Hood\r\nECHOLINK: X", "Redmond", None),
            ("Internet-connected IRLP node owned by W7RAT.\nhttp://x.example", "Portland", None),
            ("Allstar node 551580. \nSee http://x.example", "Portland", None),
            ("Nixa, MO repeater. Sponsor: Nixa ARC.", "Nixa", None),
            ("Boston, Suffolk county, MA.", "Boston", None),
            ("K7OET repeater.", "Seattle", None),
            ("Round Rock, TX repeater", "Round Rock", None),
            ("", "Portland", None),
        ] {
            assert_eq!(landmark(about, town).as_deref(), want, "{about}");
        }
    }

    fn entry(call: &str, freq: u64, lat: f64) -> Value {
        json!({"callsign": call, "latitude": lat, "longitude": -122.0, "city": "Town, OR", "mode": "FM", "encode": "100.0",
               "decode": "", "frequency": freq, "offset": -600000, "operational": 1, "restriction": ""})
    }

    #[test]
    fn picks_the_right_ones() {
        let here = Place { label: "x".into(), lat: 45.0, lon: -122.0 };
        let mut closed = entry("CLOSED", 146_800_000, 45.0);
        closed["restriction"] = json!("CLOSED");
        let mut dmr = entry("DMR", 146_860_000, 45.0);
        dmr["mode"] = json!("DMR    ");
        let mut off = entry("OFFAIR", 146_880_000, 45.0);
        off["operational"] = json!(0);
        let list = vec![
            entry("FAR", 146_940_000, 46.0),
            entry("B", 146_940_000, 45.2),
            entry("A", 147_000_000, 45.1),
            entry("A", 147_000_000, 45.1),
            entry("UHF", 442_000_000, 45.1),
            closed,
            dmr,
            off,
        ];
        let q = Query { place: Where::Exact(here.clone()), dist_km: 50.0, bands: vec![(144_000_000, 148_000_000)], open_only: true, fm_only: true };
        let got = pick(&list, &q, &here);
        assert_eq!(got.iter().map(|f| f.callsign.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        let m = &got[1].mem;
        assert_eq!((m.name.as_str(), m.comment.as_str()), ("Town", "B near Town, OR (open)"));
        assert_eq!((m.duplex.as_str(), m.offset, m.tmode.as_str(), m.rtone), ("-", 600_000, "Tone", 1000));
        assert!((got[1].dist_km - 22.24).abs() < 0.01);
    }

    /// Uses the internet: cargo test -- --ignored
    #[test]
    #[ignore]
    fn real_search() {
        let q = Query {
            place: Where::Named("Portland, OR".into()),
            dist_km: 40.0,
            bands: vec![(144_000_000, 148_000_000), (420_000_000, 450_000_000)],
            open_only: true,
            fm_only: true,
        };
        let r = search(&q, &mut |_, _| {}).unwrap();
        println!("{} | {} found | {}", r.used.label, r.found.len(), r.note);
        for f in r.found.iter().take(12) {
            println!("{:8} {:.4} {}{:.3} {} {} {:.1}km {}", f.callsign, f.mem.freq as f64 / 1e6, f.mem.duplex, f.mem.offset as f64 / 1e6, f.mem.tmode, f.mem.rtone, f.dist_km, f.site);
        }
        assert!(r.used.label.contains("Oregon") && r.found.len() > 5);
        assert!(find_places("zzqqxxyy").is_err());
    }
}
