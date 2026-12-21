//! The Baofeng UV-5R family: cable protocol and channel layout.
//! Every number here is listed with its source in app/MECHANICS.md.

use super::link::Link;
use super::{BAND_220, MODELS, Model, NAME_LEN, Progress};
use crate::model::{DTCS_CODES, Memory};
use std::ops::Range;
use std::time::Duration;

pub const BAUD: u32 = 9600;
const ACK: u8 = 0x06;

/// The picture of the radio's memory: an 8-byte identity, the main area
/// (0x0000-0x17FF) and the extra area (0x1EC0-0x1FFF).
const IDENT: usize = 8;
const MAIN_END: u16 = 0x1800;
const AUX_START: u16 = 0x1EC0;
const AUX_END: u16 = 0x2000;
pub const IMAGE_LEN: usize = IDENT + MAIN_END as usize + (AUX_END - AUX_START) as usize;
const FIRMWARE: Range<usize> = 6200..6214;

const CHANNELS: usize = 128;
const CHANNEL_AT: usize = 0x0008;
const NAME_AT: usize = 0x1008;
const RECORD: usize = 16;

/// Radios that answer but need a different program.
const OTHERS: &[([u8; 7], &str)] = &[
    ([0x50, 0x0D, 0x0C, 0x20, 0x16, 0x03, 0x28], "UV-5X3"),
    ([0x50, 0xBB, 0xFF, 0x20, 0x12, 0x06, 0x25], "UV-5G"),
];

const SILENT: &str = "The radio didn't answer. Push the cable in firmly, check the radio is on with the volume up, and that the right cable and model are chosen.";

// ---- cable protocol -------------------------------------------------------

/// One attempt at waking the radio with one of the known greetings.
fn identify_with(link: &mut dyn Link, magic: &[u8; 7], confirm: bool) -> Result<[u8; 8], String> {
    link.set_timeout(Duration::from_secs(1));
    for b in magic {
        link.write(&[*b])?;
        link.pause(10);
    }
    if link.read(1)? != [ACK] {
        return Err(SILENT.into());
    }
    link.write(&[0x02])?;
    let mut a = Vec::new();
    for _ in 0..12 {
        let b = link.read(1)?;
        a.extend_from_slice(&b);
        if b == [0xDD] {
            break;
        }
    }
    let ident: [u8; 8] = match a.len() {
        8 => [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]],
        12 => [a[0], a[3], a[5], a[7], a[8], a[9], a[10], a[11]],
        _ => return Err("The radio gave an answer this app doesn't understand. Check that the right model is chosen.".into()),
    };
    if confirm {
        link.write(&[ACK])?;
        if link.read(1)? != [ACK] {
            return Err("The radio refused to be copied. Switch it off and on, then try again.".into());
        }
    }
    Ok(ident)
}

fn identify(link: &mut dyn Link, model: &Model) -> Result<[u8; 8], String> {
    let mut last = SILENT.to_string();
    for magic in model.idents {
        match identify_with(link, magic, true) {
            Ok(id) => return Ok(id),
            Err(e) => {
                last = e;
                link.pause(2000);
            }
        }
    }
    for (magic, name) in OTHERS {
        if identify_with(link, magic, false).is_ok() {
            return Err(format!("This radio says it is a {name}, which this version can't program yet."));
        }
    }
    Err(last)
}

/// Ask for one block. Every block after the first is preceded by the radio's
/// acknowledgement of the one before.
fn read_block(link: &mut dyn Link, start: u16, size: u8, first: bool) -> Result<Vec<u8>, String> {
    let stopped = || format!("The radio stopped answering partway (at {start:04x}). Check the cable and try again.");
    let [hi, lo] = start.to_be_bytes();
    link.write(&[b'S', hi, lo, size])?;
    if !first && link.read(1)? != [ACK] {
        return Err(stopped());
    }
    let head = link.read(4)?;
    if head.len() != 4 {
        return Err(stopped());
    }
    if head != [b'X', hi, lo, size] {
        return Err("The radio sent something unexpected. Switch it off and on, then try again.".into());
    }
    let data = link.read(size as usize)?;
    if data.len() != size as usize {
        return Err(stopped());
    }
    link.write(&[ACK])?;
    link.pause(50);
    Ok(data)
}

pub fn download(link: &mut dyn Link, model: &Model, progress: Progress) -> Result<Vec<u8>, String> {
    progress(0.0, "Looking for the radio…");
    let ident = identify(link, model)?;
    // These blocks tell whether this unit drops a byte when the last 64
    // bytes are read in one go.
    read_block(link, 0x1E80, 0x40, true)?;
    read_block(link, 0x1EC0, 0x40, false)?;
    let drops_byte = read_block(link, 0x1FC0, 0x40, false)?[15] == 0xFF;

    let mut image = ident.to_vec();
    let mut blocks: Vec<(u16, u8)> = (0..MAIN_END).step_by(0x40).map(|a| (a, 0x40)).collect();
    if drops_byte {
        blocks.extend((AUX_START..0x1FC0).step_by(0x40).map(|a| (a, 0x40)));
        blocks.extend((0x1FC0..AUX_END).step_by(0x10).map(|a| (a, 0x10)));
    } else {
        blocks.extend((AUX_START..AUX_END).step_by(0x40).map(|a| (a, 0x40)));
    }
    let total = blocks.len() as f32;
    for (i, (addr, size)) in blocks.into_iter().enumerate() {
        image.extend(read_block(link, addr, size, false)?);
        progress((i + 1) as f32 / total, "Reading the radio…");
    }
    // Take the last acknowledgement off the line, so that when sending
    // follows, each answer is matched to its own block.
    if link.read(1)? != [ACK] {
        return Err("The radio stopped answering at the end of the copy. Nothing was changed. Try again.".into());
    }
    if image.len() != IMAGE_LEN {
        return Err("The copy of the radio came out incomplete. Nothing was changed. Try again.".into());
    }
    Ok(image)
}

/// Send the channel and name areas. Settings, limits and calibration live
/// elsewhere in the radio and are never written.
pub fn upload_channels(link: &mut dyn Link, image: &[u8], progress: Progress) -> Result<(), String> {
    if image.len() != IMAGE_LEN {
        return Err("The prepared data has the wrong size.".into());
    }
    let addrs: Vec<u16> = (0x0000u16..0x0800).step_by(0x10).chain((0x1000u16..0x1800).step_by(0x10)).collect();
    let total = addrs.len() as f32;
    for (i, addr) in addrs.into_iter().enumerate() {
        let at = addr as usize + IDENT;
        let [hi, lo] = addr.to_be_bytes();
        let mut msg = vec![b'X', hi, lo, 0x10];
        msg.extend_from_slice(&image[at..at + 0x10]);
        link.write(&msg)?;
        link.pause(50);
        if link.read(1)? != [ACK] {
            return Err(format!("The radio stopped accepting data (at {addr:04x})."));
        }
        progress((i + 1) as f32 / total, "Sending to the radio… don't touch the cable");
    }
    Ok(())
}

// ---- what's in the image ----------------------------------------------------

/// Another model's name when the firmware clearly belongs to that one.
pub fn better_model(model: &Model, image: &[u8]) -> Option<&'static str> {
    let version = String::from_utf8_lossy(&image[FIRMWARE]).to_string();
    let is = |m: &Model| m.firmware.iter().any(|f| version.contains(f));
    if is(model) { None } else { MODELS.iter().find(|m| is(m)).map(|m| m.short) }
}

/// First-generation UV-5R firmware: "BFB" with a number below 291. Only the
/// plain UV-5R came with it.
fn first_generation(model: &Model, image: &[u8]) -> Result<bool, String> {
    if model.short != "UV-5R" {
        return Ok(false);
    }
    let version = String::from_utf8_lossy(&image[FIRMWARE]).to_string();
    let Some((_, rest)) = version.split_once("BFB") else { return Ok(false) };
    let number: String = rest.chars().take(3).collect();
    match number.trim().parse::<u32>() {
        Ok(n) => Ok(n < 291),
        Err(_) => Err("Nothing was sent: this radio's version couldn't be recognised.".into()),
    }
}

/// Some later versions carry a 1.25 m (220 MHz) upper band instead of 70 cm.
fn bands(model: &Model, image: &[u8]) -> Result<Vec<(u64, u64)>, String> {
    let is_220 = !first_generation(model, image)? && image[3] == 0x02;
    Ok(if is_220 { vec![model.vhf, BAND_220] } else { model.usual_bands() })
}

/// The digital codes in the radio's order: the standard ones plus 645, sorted.
fn dtcs_table() -> Vec<u16> {
    let mut t = DTCS_CODES.to_vec();
    t.push(645);
    t.sort_unstable();
    t
}

/// Four bytes, two decimal digits each, lowest pair first, in tens of hertz.
fn get_freq(b: &[u8]) -> u64 {
    b.iter().rev().fold(0, |acc, x| acc * 100 + (x >> 4) as u64 * 10 + (x & 15) as u64) * 10
}

fn put_freq(b: &mut [u8], hz: u64) {
    let mut v = hz / 10;
    for x in b.iter_mut() {
        let pair = (v % 100) as u8;
        *x = ((pair / 10) << 4) | (pair % 10);
        v /= 100;
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tone {
    None,
    Ctcss(u16),
    /// Code, and whether it is sent inverted.
    Dtcs(u16, bool),
}

impl Tone {
    fn kind(self) -> &'static str {
        match self {
            Tone::None => "",
            Tone::Ctcss(_) => "Tone",
            Tone::Dtcs(..) => "DTCS",
        }
    }
}

fn get_tone(raw: u16) -> Tone {
    match raw {
        0 | 0xFFFF => Tone::None,
        600.. => Tone::Ctcss(raw),
        _ => {
            let reversed = raw > 105;
            let index = if reversed { raw - 106 } else { raw - 1 };
            dtcs_table().get(index as usize).map_or(Tone::None, |c| Tone::Dtcs(*c, reversed))
        }
    }
}

fn put_tone(t: Tone) -> Result<u16, String> {
    Ok(match t {
        Tone::None => 0,
        Tone::Ctcss(v) => v,
        Tone::Dtcs(code, reversed) => {
            let i = dtcs_table()
                .iter()
                .position(|c| *c == code)
                .ok_or_else(|| format!("digital code {code:03} isn't one this radio knows"))?;
            i as u16 + 1 + if reversed { 105 } else { 0 }
        }
    })
}

fn decode(model: &Model, image: &[u8], n: usize) -> Option<Memory> {
    let r = &image[CHANNEL_AT + n * RECORD..][..RECORD];
    if r[0] == 0xFF {
        return None;
    }
    let mut m = Memory { freq: get_freq(&r[0..4]), offset: 0, ..Default::default() };
    if m.freq == 0 {
        return None;
    }
    let tx = get_freq(&r[4..8]);
    if r[4..8] == [0xFF; 4] || r[4..8] == [0; 4] {
        m.duplex = "off".into();
    } else if tx != m.freq {
        if tx.abs_diff(m.freq) > 70_000_000 {
            m.duplex = "split".into();
            m.offset = tx;
        } else {
            m.duplex = if m.freq > tx { "-" } else { "+" }.into();
            m.offset = tx.abs_diff(m.freq);
        }
    }
    let name: String = image[NAME_AT + n * RECORD..][..NAME_LEN]
        .iter()
        .map(|b| if (0x20..0x7F).contains(b) { *b as char } else { ' ' })
        .collect();
    m.name = name.trim_end().to_string();

    let rx_tone = get_tone(u16::from_le_bytes([r[8], r[9]]));
    let tx_tone = get_tone(u16::from_le_bytes([r[10], r[11]]));
    let mut polarity = ['N', 'N'];
    match tx_tone {
        Tone::Ctcss(v) => m.rtone = v,
        Tone::Dtcs(c, rev) => {
            m.dtcs = c;
            if rev {
                polarity[0] = 'R';
            }
        }
        Tone::None => {}
    }
    match rx_tone {
        Tone::Ctcss(v) => m.ctone = v,
        Tone::Dtcs(c, rev) => {
            m.rx_dtcs = c;
            if rev {
                polarity[1] = 'R';
            }
        }
        Tone::None => {}
    }
    m.dtcs_polarity = polarity.iter().collect();
    m.tmode = match (tx_tone, rx_tone) {
        (Tone::None, Tone::None) => "",
        (Tone::Ctcss(_), Tone::None) => "Tone",
        (Tone::Ctcss(a), Tone::Ctcss(b)) if a == b => "TSQL",
        (Tone::Dtcs(a, _), Tone::Dtcs(b, _)) if a == b => "DTCS",
        _ => {
            m.cross_mode = format!("{}->{}", tx_tone.kind(), rx_tone.kind());
            "Cross"
        }
    }
    .into();
    m.power = model.powers.get((r[14] & 3) as usize).unwrap_or(&model.powers[0]).1.into();
    m.mode = if r[15] & 0x40 != 0 { "FM" } else { "NFM" }.into();
    m.skip = if r[15] & 0x04 != 0 { "" } else { "S" }.into();
    m.tuning_step = crate::bandplan::required_step(m.freq).unwrap_or(500);
    Some(m)
}

pub fn decode_all(model: &Model, image: &[u8]) -> Vec<Memory> {
    (0..CHANNELS).filter_map(|n| decode(model, image, n)).collect()
}

fn encode(model: &Model, m: &Memory) -> Result<[u8; RECORD], String> {
    let mut r = [0u8; RECORD];
    put_freq(&mut r[0..4], m.freq);
    match m.tx_freq() {
        Some(tx) => put_freq(&mut r[4..8], tx),
        None => r[4..8].fill(0xFF),
    }
    let pol = m.dtcs_polarity.as_bytes();
    let (tx_rev, rx_rev) = (pol.first() == Some(&b'R'), pol.get(1) == Some(&b'R'));
    let (tx, rx) = match m.tmode.as_str() {
        "Tone" => (Tone::Ctcss(m.rtone), Tone::None),
        "TSQL" => (Tone::Ctcss(m.ctone), Tone::Ctcss(m.ctone)),
        "DTCS" => (Tone::Dtcs(m.dtcs, tx_rev), Tone::Dtcs(m.dtcs, rx_rev)),
        "Cross" => {
            let (send, hear) = m.cross_mode.split_once("->").unwrap_or(("", ""));
            let tx = match send {
                "Tone" => Tone::Ctcss(m.rtone),
                "DTCS" => Tone::Dtcs(m.dtcs, tx_rev),
                _ => Tone::None,
            };
            let rx = match hear {
                "Tone" => Tone::Ctcss(m.ctone),
                "DTCS" => Tone::Dtcs(m.rx_dtcs, rx_rev),
                _ => Tone::None,
            };
            (tx, rx)
        }
        _ => (Tone::None, Tone::None),
    };
    r[8..10].copy_from_slice(&put_tone(rx)?.to_le_bytes());
    r[10..12].copy_from_slice(&put_tone(tx)?.to_le_bytes());
    r[14] = model.power_index(&m.power) as u8;
    let wide = if m.mode == "FM" { 0x40 } else { 0 };
    let scan = if m.skip != "S" { 0x04 } else { 0 };
    r[15] = wide | scan;
    Ok(r)
}

/// Put a channel list into a copy of the radio's own image.
pub fn build_image(model: &Model, before: &[u8], chans: &[Memory], notes: &mut Vec<String>) -> Result<(Vec<u8>, usize), String> {
    let bands = bands(model, before)?;
    let mut image = before.to_vec();
    let mut slot = 0;
    for m in chans {
        let title = if m.name.is_empty() { crate::model::pretty_freq(m.freq) } else { m.name.clone() };
        if model.blocker(m, &bands).is_some() {
            notes.push(format!("Left out \"{title}\": this radio can't use it."));
            continue;
        }
        if slot == CHANNELS {
            notes.push(format!("Left out \"{title}\" and everything after it: the radio is full."));
            break;
        }
        let mut rec = match encode(model, m) {
            Ok(r) => r,
            Err(why) => {
                notes.push(format!("Left out \"{title}\": {why}."));
                continue;
            }
        };
        // A channel that was already in the radio keeps its busy-lock and
        // caller-ID choices, which this app doesn't show.
        let old = before[CHANNEL_AT..CHANNEL_AT + CHANNELS * RECORD].chunks_exact(RECORD).find(|o| o[..8] == rec[..8]);
        if let Some(o) = old {
            rec[12] = o[12] & 0x0F;
            rec[15] |= o[15] & 0x0B;
        }
        image[CHANNEL_AT + slot * RECORD..][..RECORD].copy_from_slice(&rec);
        let name = &mut image[NAME_AT + slot * RECORD..][..NAME_LEN];
        name.fill(0xFF);
        for (d, s) in name.iter_mut().zip(model.fit_name(&m.name).bytes()) {
            *d = s;
        }
        slot += 1;
    }
    if slot == 0 {
        return Err("Nothing was sent: none of the channels in your list fit this radio.".into());
    }
    for n in slot..CHANNELS {
        image[CHANNEL_AT + n * RECORD..][..RECORD].fill(0xFF);
        image[NAME_AT + n * RECORD..][..RECORD].fill(0xFF);
    }
    Ok((image, slot))
}

/// Put the channels of an earlier safety copy back, if it's from this radio type.
pub fn image_from_copy(before: &[u8], copy: &[u8]) -> Result<(Vec<u8>, usize), String> {
    if copy.len() != IMAGE_LEN {
        return Err("Nothing was sent: that file isn't a safety copy from this app.".into());
    }
    if copy[..IDENT] != before[..IDENT] || copy[FIRMWARE] != before[FIRMWARE] {
        return Err("Nothing was sent: that safety copy came from a different radio.".into());
    }
    let mut image = before.to_vec();
    for start in [CHANNEL_AT, NAME_AT] {
        let area = start..start + CHANNELS * RECORD;
        image[area.clone()].copy_from_slice(&copy[area]);
    }
    let used = image[CHANNEL_AT..].chunks_exact(RECORD).take(CHANNELS).filter(|r| r[0] != 0xFF).count();
    Ok((image, used))
}

#[cfg(test)]
mod tests {
    use super::super::practice::PracticeRadio;
    use super::*;

    fn read(radio: &mut PracticeRadio, model: &Model) -> Result<Vec<u8>, String> {
        download(radio, model, &mut |_, _| {})
    }

    fn send(radio: &mut PracticeRadio, image: &[u8]) -> Result<(), String> {
        upload_channels(radio, image, &mut |_, _| {})
    }

    fn samples() -> Vec<Memory> {
        let base = Memory { freq: 146_940_000, name: "W1ABC".into(), power: "4.0W".into(), offset: 0, ..Default::default() };
        let b = || base.clone();
        vec![
            Memory { duplex: "-".into(), offset: 600_000, tmode: "Tone".into(), rtone: 1000, ..b() },
            Memory { freq: 442_225_000, duplex: "+".into(), offset: 5_000_000, tmode: "TSQL".into(), ctone: 1072, rtone: 1072, ..b() },
            Memory { tmode: "DTCS".into(), dtcs: 754, rx_dtcs: 754, dtcs_polarity: "RN".into(), ..b() },
            Memory { tmode: "Cross".into(), cross_mode: "Tone->DTCS".into(), rx_dtcs: 645, ..b() },
            Memory { freq: 162_550_000, duplex: "off".into(), ..b() },
            Memory { freq: 145_800_000, duplex: "split".into(), offset: 435_250_000, ..b() },
            Memory { freq: 462_562_500, mode: "NFM".into(), skip: "S".into(), power: "1.0W".into(), tuning_step: 1250, ..b() },
        ]
    }

    #[test]
    fn known_bytes() {
        let r = encode(&MODELS[0], &samples()[0]).unwrap();
        // 146.940 -> 14694000 tens of Hz, lowest pair first; 146.340 to send.
        assert_eq!(r[..8], [0x00, 0x40, 0x69, 0x14, 0x00, 0x40, 0x63, 0x14]);
        assert_eq!(r[8..12], [0, 0, 0xE8, 0x03]);
        assert_eq!(r[12..], [0, 0, 0, 0x44]);
    }

    #[test]
    fn channels_survive_the_radio() {
        for model in MODELS {
            let mut radio = PracticeRadio::blank(model);
            let before = read(&mut radio, model).unwrap();
            let mut notes = vec![];
            let (after, n) = build_image(model, &before, &samples(), &mut notes).unwrap();
            assert_eq!((n, notes.len()), (7, 0));
            send(&mut radio, &after).unwrap();
            let mut want = samples();
            for m in &mut want {
                m.power = model.powers[model.power_index(&m.power)].1.into();
            }
            let again = read(&mut radio, model).unwrap();
            assert_eq!(decode_all(model, &again), want);
        }
    }

    #[test]
    fn only_channel_areas_change() {
        let model = &MODELS[0];
        let mut radio = PracticeRadio::new_seeded(model);
        let old = radio.memory().to_vec();
        let before = read(&mut radio, model).unwrap();
        assert_eq!(radio.memory(), &old[..], "reading must change nothing");
        let (after, _) = build_image(model, &before, &samples(), &mut vec![]).unwrap();
        send(&mut radio, &after).unwrap();
        for (a, (x, y)) in old.iter().zip(radio.memory()).enumerate() {
            if !(a < 0x800 || (0x1000..0x1800).contains(&a)) {
                assert_eq!(x, y, "address {a:04x} changed");
            }
        }
        // And the safety copy brings everything back.
        let now = read(&mut radio, model).unwrap();
        let (back, _) = image_from_copy(&now, &before).unwrap();
        send(&mut radio, &back).unwrap();
        assert_eq!(radio.memory(), &old[..]);
    }

    #[test]
    fn dropped_byte_units_still_read() {
        let model = &MODELS[0];
        let mut radio = PracticeRadio::blank(model);
        radio.poke(0x1FCF, 0xFF);
        assert_eq!(read(&mut radio, model).unwrap().len(), IMAGE_LEN);
    }

    #[test]
    fn unplugged_cable_is_an_error() {
        let model = &MODELS[0];
        for after in [0, 5, 300, 6900] {
            let mut radio = PracticeRadio::blank(model);
            radio.unplug_after(after);
            assert!(read(&mut radio, model).is_err());
        }
        let mut radio = PracticeRadio::blank(model);
        let image = read(&mut radio, model).unwrap();
        radio.unplug_after(10);
        assert!(send(&mut radio, &image).is_err());
    }

    #[test]
    fn upper_band_of_220_versions() {
        let upper = |model: &Model, version: &[u8; 6], tag: u8| {
            let mut image = vec![0u8; IMAGE_LEN];
            image[FIRMWARE][..6].copy_from_slice(version);
            image[3] = tag;
            bands(model, &image).map(|b| b[1])
        };
        let (r, hp) = (&MODELS[0], &MODELS[1]);
        assert_eq!(upper(r, b"BFB297", 2), Ok(BAND_220));
        assert_eq!(upper(r, b"BFB291", 2), Ok(BAND_220));
        assert_eq!(upper(r, b"BFB290", 2), Ok(r.uhf));
        assert_eq!(upper(r, b"BFB297", 4), Ok(r.uhf));
        assert_eq!(upper(hp, b"BFB290", 2), Ok(BAND_220));
        assert!(upper(r, b"BFB2x7", 2).is_err());
    }

    #[test]
    fn wrong_model_is_noticed() {
        let mut hp = PracticeRadio::blank(&MODELS[1]);
        let image = read(&mut hp, &MODELS[1]).unwrap();
        assert_eq!(better_model(&MODELS[0], &image), Some("BF-F8HP"));
        assert_eq!(better_model(&MODELS[1], &image), None);
    }
}
