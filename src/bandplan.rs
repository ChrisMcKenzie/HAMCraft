//! What a typed frequency fills in: look it up in the North American band
//! plan. Every range containing the frequency applies, widest first, so the
//! narrowest one wins. Values and rule: app/MECHANICS.md, "Band plan".

#[derive(Default)]
pub struct Defaults {
    pub duplex: &'static str,
    /// Zero when the plan names no offset here.
    pub offset: u64,
    /// In 1/100 kHz.
    pub step: Option<u32>,
    pub mode: Option<&'static str>,
}

struct Range {
    from: u64,
    to: u64,
    /// Signed shift in Hz.
    shift: i64,
    /// Shown direction, where the plan states one itself.
    direction: Option<&'static str>,
    /// Tuning step in 1/100 kHz, 0 where the plan names none.
    step: u32,
    mode: &'static str,
}

const fn range(khz_from: u64, khz_to: u64, khz_shift: i64, step: u32, mode: &'static str) -> Range {
    Range { from: khz_from * 1000, to: khz_to * 1000, shift: khz_shift * 1000, direction: None, step, mode }
}

#[rustfmt::skip]
const PLAN: &[Range] = &[
    range(29_520, 29_700, 0, 1000, "NFM"),
    range(29_620, 29_690, -100, 0, ""),
    range(29_520, 29_590, 0, 1000, "FM"),
    range(29_610, 29_700, -890, 1000, "FM"),
    range(50_800, 51_000, 0, 2000, ""),
    range(51_120, 51_180, 0, 1000, ""),
    range(51_620, 51_980, -500, 0, ""),
    range(52_020, 52_040, 0, 0, "FM"),
    range(52_500, 52_980, -500, 2000, "FM"),
    range(53_000, 53_100, 0, 0, "FM"),
    range(53_100, 53_400, 0, 10000, ""),
    range(53_500, 53_980, -500, 0, ""),
    range(53_500, 53_800, 0, 10000, ""),
    range(144_600, 144_900, 0, 0, "FM"),
    range(144_900, 145_100, 0, 1000, "FM"),
    range(145_100, 145_200, -600, 0, ""),
    range(145_200, 145_500, -600, 0, "FM"),
    range(146_610, 146_970, -600, 0, ""),
    range(147_000, 147_390, 600, 0, ""),
    range(223_400, 223_520, 0, 0, "FM"),
    range(223_850, 224_980, -1_600, 0, "FM"),
    range(438_000, 444_000, 5_000, 0, ""),
    range(442_000, 445_000, 5_000, 0, ""),
    range(447_000, 450_000, -5_000, 0, ""),
    // GMRS: the offset is remembered but the channel starts as simplex.
    Range { direction: Some(""), ..range(462_550, 462_725, 5_000, 0, "") },
    range(927_000, 927_075, -25_000, 1250, ""),
    range(927_125, 928_000, -25_000, 1250, ""),
    range(1_246_000, 1_248_000, 0, 0, "FM"),
    range(1_258_000, 1_260_000, 0, 0, "FM"),
    range(1_270_000, 1_276_000, 0, 2500, ""),
    range(1_282_000, 1_288_000, -12_000, 2500, ""),
    range(1_290_000, 1_294_000, -20_000, 2500, ""),
    range(1_294_000, 1_295_000, 0, 0, "FM"),
];

pub fn defaults_for(freq: u64) -> Defaults {
    let mut hits: Vec<&Range> = PLAN.iter().filter(|r| (r.from..=r.to).contains(&freq)).collect();
    hits.sort_by_key(|r| std::cmp::Reverse(r.to - r.from));
    let mut d = Defaults::default();
    for r in hits {
        if r.shift != 0 {
            d.offset = r.shift.unsigned_abs();
            d.duplex = r.direction.unwrap_or(if r.shift > 0 { "+" } else { "-" });
        }
        if r.step != 0 {
            d.step = Some(r.step);
        }
        if !r.mode.is_empty() {
            d.mode = Some(r.mode);
        }
    }
    // The plan's step only counts when it lands on the frequency.
    d.step = d.step.filter(|s| freq.is_multiple_of(*s as u64 * 10)).or_else(|| required_step(freq));
    d
}

/// The first tuning step that lands on the frequency, in 1/100 kHz.
pub fn required_step(freq: u64) -> Option<u32> {
    [500u32, 1000, 1250, 625, 250, 100, 50, 833, 25].into_iter().find(|step| {
        if *step == 833 {
            matches!(freq % 25_000, 8330 | 8333 | 16660 | 16666)
        } else {
            freq % (*step as u64 * 10) == 0
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifts() {
        let d = |f| {
            let x = defaults_for(f);
            (x.duplex, x.offset)
        };
        assert_eq!(d(146_940_000), ("-", 600_000));
        assert_eq!(d(147_390_000), ("+", 600_000));
        assert_eq!(d(146_520_000), ("", 0));
        assert_eq!(d(442_225_000), ("+", 5_000_000));
        assert_eq!(d(447_500_000), ("-", 5_000_000));
        assert_eq!(d(462_600_000), ("", 5_000_000));
        assert_eq!(d(224_500_000), ("-", 1_600_000));
        assert_eq!(d(29_650_000), ("-", 100_000));
        assert_eq!(d(29_615_000), ("-", 890_000));
    }

    #[test]
    fn width_and_plan_step() {
        let d = |f| {
            let x = defaults_for(f);
            (x.mode, x.step)
        };
        assert_eq!(d(145_010_000), (Some("FM"), Some(1000)));
        assert_eq!(d(145_015_000), (Some("FM"), Some(500)));
        assert_eq!(d(52_520_000), (Some("FM"), Some(2000)));
        assert_eq!(d(927_012_500), (None, Some(1250)));
        assert_eq!(d(29_600_000), (Some("NFM"), Some(1000)));
        assert_eq!(d(146_520_000), (None, Some(500)));
    }

    #[test]
    fn steps() {
        assert_eq!(required_step(146_520_000), Some(500));
        assert_eq!(required_step(462_562_500), Some(1250));
        assert_eq!(required_step(443_006_250), Some(625));
    }
}
