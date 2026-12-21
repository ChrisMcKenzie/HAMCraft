//! Ready-made channel lists (public frequency allocations), the simple
//! counterpart of the original's "stock configs" menu.

use crate::model::Memory;

pub struct StockList {
    pub title: &'static str,
    pub about: &'static str,
    build: fn() -> Vec<Memory>,
}

impl StockList {
    pub fn channels(&self) -> Vec<Memory> {
        (self.build)()
    }
}

pub const LISTS: &[StockList] = &[
    StockList {
        title: "US FRS / GMRS channels",
        about: "The 22 family and general radio channels, plus the 8 GMRS repeater pairs",
        build: frs_gmrs,
    },
    StockList {
        title: "US weather radio",
        about: "The 7 NOAA weather broadcast channels (listen only)",
        build: weather,
    },
    StockList {
        title: "US MURS channels",
        about: "The 5 licence-free VHF channels",
        build: murs,
    },
    StockList {
        title: "US ham calling frequencies",
        about: "National simplex calling frequencies for 6 m, 2 m, 1.25 m and 70 cm",
        build: calling,
    },
];

fn simple(name: &str, hz: u64, mode: &str, step_centi_khz: u32) -> Memory {
    let mut m = Memory::default();
    m.name = name.to_string();
    m.freq = hz;
    m.mode = mode.to_string();
    m.tuning_step = step_centi_khz;
    m
}

fn frs_gmrs() -> Vec<Memory> {
    let mut out = Vec::new();
    // Channels 1-7: 462.5625 + 25 kHz steps; 8-14: 467.5625 + 25 kHz; 15-22: 462.550 + 25 kHz.
    for ch in 1..=22u64 {
        let hz = match ch {
            1..=7 => 462_562_500 + (ch - 1) * 25_000,
            8..=14 => 467_562_500 + (ch - 8) * 25_000,
            _ => 462_550_000 + (ch - 15) * 25_000,
        };
        let mut m = simple(&format!("FRS {ch}"), hz, "NFM", 1250);
        m.offset = 5_000_000;
        m.power = if (8..=14).contains(&ch) { "0.5W" } else { "2W" }.to_string();
        out.push(m);
    }
    for ch in 15..=22u64 {
        let hz = 462_550_000 + (ch - 15) * 25_000;
        let khz = (hz / 1000) % 1000;
        let mut m = simple(&format!("GMRS {khz}/{ch}R"), hz, "FM", 1250);
        m.duplex = "+".to_string();
        m.offset = 5_000_000;
        m.power = "50W".to_string();
        m.comment = "GMRS repeater channel (licence needed)".to_string();
        out.push(m);
    }
    out
}

fn weather() -> Vec<Memory> {
    // WX1..WX7 in the conventional channel order.
    let f = [162_550_000u64, 162_400_000, 162_475_000, 162_425_000, 162_450_000, 162_500_000, 162_525_000];
    f.iter()
        .enumerate()
        .map(|(i, hz)| {
            let mut m = simple(&format!("WX {}", i + 1), *hz, "FM", 500);
            m.duplex = "off".to_string();
            m.comment = "Weather broadcast".to_string();
            m
        })
        .collect()
}

fn murs() -> Vec<Memory> {
    vec![
        simple("MURS 1", 151_820_000, "NFM", 500),
        simple("MURS 2", 151_880_000, "NFM", 500),
        simple("MURS 3", 151_940_000, "NFM", 500),
        simple("Blue Dot", 154_570_000, "FM", 500),
        simple("Green Dot", 154_600_000, "FM", 500),
    ]
}

fn calling() -> Vec<Memory> {
    vec![
        simple("6m Call", 52_525_000, "FM", 500),
        simple("2m Call", 146_520_000, "FM", 500),
        simple("220 Call", 223_500_000, "FM", 500),
        simple("70cm Call", 446_000_000, "FM", 500),
    ]
}
