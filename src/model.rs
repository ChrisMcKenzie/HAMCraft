//! The channel ("memory") model and the channel-file format.
//! Values and rules follow app/MECHANICS.md.

use std::path::Path;

/// CTCSS tones in tenths of a hertz (885 = 88.5 Hz).
pub const TONES: &[u16] = &[
    670, 693, 719, 744, 770, 797, 825, 854, 885, 915, 948, 974, 1000, 1035, 1072, 1109, 1148, 1188,
    1230, 1273, 1318, 1365, 1413, 1462, 1514, 1567, 1598, 1622, 1655, 1679, 1713, 1738, 1773, 1799,
    1835, 1862, 1899, 1928, 1966, 1995, 2035, 2065, 2107, 2181, 2257, 2291, 2336, 2418, 2503, 2541,
];

/// DTCS codes, written as the decimal reading of their octal digits (23 = "023").
pub const DTCS_CODES: &[u16] = &[
    23, 25, 26, 31, 32, 36, 43, 47, 51, 53, 54, 65, 71, 72, 73, 74, 114, 115, 116, 122, 125, 131,
    132, 134, 143, 145, 152, 155, 156, 162, 165, 172, 174, 205, 212, 223, 225, 226, 243, 244, 245,
    246, 251, 252, 255, 261, 263, 265, 266, 271, 274, 306, 311, 315, 325, 331, 332, 343, 346, 351,
    356, 364, 365, 371, 411, 412, 413, 423, 431, 432, 445, 446, 452, 454, 455, 462, 464, 465, 466,
    503, 506, 516, 523, 526, 532, 546, 565, 606, 612, 624, 627, 631, 632, 654, 662, 664, 703, 712,
    723, 731, 732, 734, 743, 754,
];

pub const TONE_MODES: &[&str] = &["", "Tone", "TSQL", "DTCS", "DTCS-R", "TSQL-R", "Cross"];

pub const CROSS_MODES: &[&str] = &[
    "Tone->Tone",
    "DTCS->",
    "->DTCS",
    "Tone->DTCS",
    "DTCS->Tone",
    "->Tone",
    "DTCS->DTCS",
    "Tone->",
];

pub const DUPLEXES: &[&str] = &["", "+", "-", "split", "off"];

/// Tuning steps in hundredths of a kHz (500 = 5.00 kHz).
pub const TUNING_STEPS: &[u32] = &[
    500, 625, 1000, 1250, 1500, 2000, 2500, 3000, 5000, 10000, 12500, 20000, 900, 100, 250, 833,
];

pub const DTCS_POLARITIES: &[&str] = &["NN", "NR", "RN", "RR"];

#[derive(Clone, Debug, PartialEq)]
pub struct Memory {
    pub name: String,
    /// Receive frequency in Hz.
    pub freq: u64,
    /// "", "+", "-", "split" or "off".
    pub duplex: String,
    /// Offset in Hz (the transmit frequency itself when duplex is "split").
    pub offset: u64,
    pub tmode: String,
    pub rtone: u16,
    pub ctone: u16,
    pub dtcs: u16,
    pub rx_dtcs: u16,
    pub dtcs_polarity: String,
    pub cross_mode: String,
    pub mode: String,
    pub tuning_step: u32,
    pub skip: String,
    pub power: String,
    pub comment: String,
}

impl Default for Memory {
    fn default() -> Self {
        Memory {
            name: String::new(),
            freq: 0,
            duplex: String::new(),
            offset: 600_000,
            tmode: String::new(),
            rtone: 885,
            ctone: 885,
            dtcs: 23,
            rx_dtcs: 23,
            dtcs_polarity: "NN".into(),
            cross_mode: "Tone->Tone".into(),
            mode: "FM".into(),
            tuning_step: 500,
            skip: String::new(),
            power: String::new(),
            comment: String::new(),
        }
    }
}

impl Memory {
    /// The frequency the radio transmits on, or None when transmit is off.
    pub fn tx_freq(&self) -> Option<u64> {
        match self.duplex.as_str() {
            "+" => Some(self.freq + self.offset),
            "-" => Some(self.freq.saturating_sub(self.offset)),
            "split" => Some(self.offset),
            "off" => None,
            _ => Some(self.freq),
        }
    }
}

pub fn format_tone(t: u16) -> String {
    format!("{}.{}", t / 10, t % 10)
}

pub fn format_dtcs(c: u16) -> String {
    format!("{c:03}")
}

pub fn format_step(s: u32) -> String {
    format!("{}.{:02}", s / 100, s % 100)
}

/// "146.520000" style, six decimals.
pub fn format_freq(hz: u64) -> String {
    format!("{}.{:06}", hz / 1_000_000, hz % 1_000_000)
}

/// Short form for people: trailing zeros trimmed down to three decimals.
pub fn pretty_freq(hz: u64) -> String {
    let mut s = format_freq(hz);
    while s.ends_with('0') && s.split('.').nth(1).map(|d| d.len() > 3).unwrap_or(false) {
        s.pop();
    }
    s
}

/// Parse "146.52", "146", ".52", " 146.520000 " into Hz. The fraction is
/// padded/cut to six digits rather than going through floating point.
pub fn parse_freq(text: &str) -> Result<u64, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(0);
    }
    let bad = || format!("\"{t}\" isn't a frequency. Use MHz, like 146.520");
    let (mhz, khz) = match t.split_once('.') {
        Some((a, b)) => (a, b),
        None => (t, ""),
    };
    if !mhz.chars().all(|c| c.is_ascii_digit()) || !khz.chars().all(|c| c.is_ascii_digit()) {
        return Err(bad());
    }
    if mhz.is_empty() && khz.is_empty() {
        return Err(bad());
    }
    let mhz_v: u64 = if mhz.is_empty() { 0 } else { mhz.parse().map_err(|_| bad())? };
    if khz.len() > 6 {
        return Err(format!("\"{t}\" has more than 6 digits after the point"));
    }
    let mut frac = khz.to_string();
    while frac.len() < 6 {
        frac.push('0');
    }
    let frac_v: u64 = frac.parse().map_err(|_| bad())?;
    Ok(mhz_v * 1_000_000 + frac_v)
}

fn parse_tone(text: &str) -> Option<u16> {
    let v: f64 = text.trim().parse().ok()?;
    let t = (v * 10.0).round() as i64;
    if (0..=u16::MAX as i64).contains(&t) { Some(t as u16) } else { None }
}

fn parse_step(text: &str) -> Option<u32> {
    let v: f64 = text.trim().parse().ok()?;
    Some((v * 100.0).round() as u32)
}

pub const CSV_HEADER: &[&str] = &[
    "Location",
    "Name",
    "Frequency",
    "Duplex",
    "Offset",
    "Tone",
    "rToneFreq",
    "cToneFreq",
    "DtcsCode",
    "DtcsPolarity",
    "RxDtcsCode",
    "CrossMode",
    "Mode",
    "TStep",
    "Skip",
    "Power",
    "Comment",
    "URCALL",
    "RPT1CALL",
    "RPT2CALL",
    "DVCODE",
];

pub fn to_csv_row(number: usize, m: &Memory) -> Vec<String> {
    vec![
        number.to_string(),
        m.name.clone(),
        format_freq(m.freq),
        m.duplex.clone(),
        format_freq(m.offset),
        m.tmode.clone(),
        format_tone(m.rtone),
        format_tone(m.ctone),
        format_dtcs(m.dtcs),
        m.dtcs_polarity.clone(),
        format_dtcs(m.rx_dtcs),
        m.cross_mode.clone(),
        m.mode.clone(),
        format_step(m.tuning_step),
        m.skip.clone(),
        m.power.clone(),
        m.comment.clone(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
    ]
}

pub struct Loaded {
    pub channels: Vec<Memory>,
    /// Rows that were skipped, in plain words.
    pub problems: Vec<String>,
}

/// Read a channel file. Columns are matched by header name, in any order;
/// unknown columns are ignored and missing ones keep their defaults.
pub fn load_csv(path: &Path) -> Result<Loaded, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Couldn't open that file: {e}"))?;
    let text = String::from_utf8_lossy(&bytes);
    load_csv_text(text.trim_start_matches('\u{feff}'))
}

pub fn load_csv_text(text: &str) -> Result<Loaded, String> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let mut header: Option<Vec<String>> = None;
    let mut rows: Vec<(i64, Memory)> = Vec::new();
    let mut problems = Vec::new();
    for (lineno, rec) in rdr.records().enumerate() {
        let rec = match rec {
            Ok(r) => r,
            Err(e) => {
                problems.push(format!("Line {}: {e}", lineno + 1));
                continue;
            }
        };
        let fields: Vec<String> = rec.iter().map(|s| s.to_string()).collect();
        if fields.iter().all(|f| f.trim().is_empty()) {
            continue;
        }
        if fields[0].starts_with('#') {
            continue;
        }
        let Some(hdr) = &header else {
            header = Some(fields.iter().map(|s| s.trim().to_string()).collect());
            continue;
        };
        let mut m = Memory::default();
        let mut number: i64 = rows.len() as i64;
        let mut ok = true;
        for (i, val) in fields.iter().enumerate() {
            let Some(col) = hdr.get(i) else { break };
            let v = val.trim();
            match col.as_str() {
                "Location" => {
                    if let Ok(n) = v.parse::<i64>() {
                        number = n;
                    }
                }
                "Name" => m.name = val.to_string(),
                "Frequency" => match parse_freq(v) {
                    Ok(f) => m.freq = f,
                    Err(e) => {
                        problems.push(format!("Line {}: {e}", lineno + 1));
                        ok = false;
                    }
                },
                "Duplex" => {
                    if DUPLEXES.contains(&v) {
                        m.duplex = v.to_string();
                    }
                }
                "Offset" => {
                    if let Ok(f) = parse_freq(v) {
                        m.offset = f;
                    }
                }
                "Tone" => {
                    if TONE_MODES.contains(&v) {
                        m.tmode = v.to_string();
                    }
                }
                "rToneFreq" => {
                    if let Some(t) = parse_tone(v) {
                        m.rtone = t;
                    }
                }
                "cToneFreq" => {
                    if let Some(t) = parse_tone(v) {
                        m.ctone = t;
                    }
                }
                "DtcsCode" => {
                    if let Ok(c) = v.parse::<u16>() {
                        m.dtcs = c;
                    }
                }
                "RxDtcsCode" => {
                    if let Ok(c) = v.parse::<u16>() {
                        m.rx_dtcs = c;
                    }
                }
                "DtcsPolarity" => {
                    if DTCS_POLARITIES.contains(&v) {
                        m.dtcs_polarity = v.to_string();
                    }
                }
                "CrossMode" => {
                    if CROSS_MODES.contains(&v) {
                        m.cross_mode = v.to_string();
                    }
                }
                "Mode" => {
                    if !v.is_empty() {
                        m.mode = v.to_string();
                    }
                }
                "TStep" => {
                    if let Some(s) = parse_step(v) {
                        m.tuning_step = s;
                    }
                }
                "Skip" => m.skip = v.to_string(),
                "Power" => m.power = v.to_string(),
                "Comment" => m.comment = val.to_string(),
                _ => {}
            }
        }
        if ok && m.freq > 0 {
            rows.push((number, m));
        }
    }
    if header.is_none() {
        return Err("That file is empty.".into());
    }
    let hdr = header.unwrap();
    if !hdr.iter().any(|h| h == "Frequency") {
        return Err("That doesn't look like a channel file (no \"Frequency\" column).".into());
    }
    rows.sort_by_key(|(n, _)| *n);
    Ok(Loaded { channels: rows.into_iter().map(|(_, m)| m).collect(), problems })
}

pub fn save_csv(path: &Path, first_number: usize, chans: &[Memory]) -> Result<(), String> {
    let mut w = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(Vec::new());
    w.write_record(CSV_HEADER).map_err(|e| e.to_string())?;
    for (i, m) in chans.iter().enumerate() {
        w.write_record(to_csv_row(first_number + i, m)).map_err(|e| e.to_string())?;
    }
    let data = w.into_inner().map_err(|e| e.to_string())?;
    std::fs::write(path, data).map_err(|e| format!("Couldn't save the file: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freq_round_trip() {
        assert_eq!(parse_freq("146.52").unwrap(), 146_520_000);
        assert_eq!(parse_freq(" 462.562500 ").unwrap(), 462_562_500);
        assert_eq!(parse_freq("146").unwrap(), 146_000_000);
        assert_eq!(parse_freq(".6").unwrap(), 600_000);
        assert_eq!(format_freq(146_520_000), "146.520000");
        assert_eq!(pretty_freq(462_562_500), "462.5625");
        assert_eq!(pretty_freq(146_520_000), "146.520");
        assert!(parse_freq("abc").is_err());
    }

    #[test]
    fn csv_round_trip() {
        let mut m = Memory::default();
        m.name = "W1ABC".into();
        m.freq = 146_940_000;
        m.duplex = "-".into();
        m.tmode = "Tone".into();
        m.rtone = 1000;
        m.comment = "Hill, with a comma".into();
        let dir = std::env::temp_dir().join("hamcraft-test.csv");
        save_csv(&dir, 0, &[m.clone()]).unwrap();
        let back = load_csv(&dir).unwrap();
        assert_eq!(back.channels, vec![m]);
    }

    #[test]
    fn reads_stock_style_file() {
        let text = "Location,Name,Frequency,Duplex,Offset,Tone,rToneFreq,cToneFreq,DtcsCode,DtcsPolarity,Mode,TStep,Skip,Power,Comment\n1,FRS 1,462.562500,,5.000000,,88.5,88.5,023,NN,NFM,12.50,,2W,\n";
        let l = load_csv_text(text).unwrap();
        assert_eq!(l.channels.len(), 1);
        assert_eq!(l.channels[0].freq, 462_562_500);
        assert_eq!(l.channels[0].mode, "NFM");
        assert_eq!(l.channels[0].tuning_step, 1250);
        assert_eq!(l.channels[0].power, "2W");
    }
}
