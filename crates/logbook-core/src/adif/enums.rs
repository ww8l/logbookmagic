//! ADIF band and mode enumerations, from the public ADIF specification.

/// ADIF bands: name and inclusive edges in hertz.
pub const BANDS: &[(&str, u64, u64)] = &[
    ("2190m", 135_700, 137_800),
    ("630m", 472_000, 479_000),
    ("560m", 501_000, 504_000),
    ("160m", 1_800_000, 2_000_000),
    ("80m", 3_500_000, 4_000_000),
    ("60m", 5_060_000, 5_450_000),
    ("40m", 7_000_000, 7_300_000),
    ("30m", 10_100_000, 10_150_000),
    ("20m", 14_000_000, 14_350_000),
    ("17m", 18_068_000, 18_168_000),
    ("15m", 21_000_000, 21_450_000),
    ("12m", 24_890_000, 24_990_000),
    ("10m", 28_000_000, 29_700_000),
    ("8m", 40_000_000, 45_000_000),
    ("6m", 50_000_000, 54_000_000),
    ("5m", 54_000_001, 69_900_000),
    ("4m", 70_000_000, 71_000_000),
    ("2m", 144_000_000, 148_000_000),
    ("1.25m", 222_000_000, 225_000_000),
    ("70cm", 420_000_000, 450_000_000),
    ("33cm", 902_000_000, 928_000_000),
    ("23cm", 1_240_000_000, 1_300_000_000),
    ("13cm", 2_300_000_000, 2_450_000_000),
    ("9cm", 3_300_000_000, 3_500_000_000),
    ("6cm", 5_650_000_000, 5_925_000_000),
    ("3cm", 10_000_000_000, 10_500_000_000),
    ("1.25cm", 24_000_000_000, 24_250_000_000),
    ("6mm", 47_000_000_000, 47_200_000_000),
    ("4mm", 75_500_000_000, 81_000_000_000),
    ("2.5mm", 119_980_000_000, 123_000_000_000),
    ("2mm", 134_000_000_000, 149_000_000_000),
    ("1mm", 241_000_000_000, 250_000_000_000),
    ("submm", 300_000_000_000, 7_500_000_000_000),
];

/// The band containing a frequency, if any.
pub fn band_for_freq(hz: u64) -> Option<&'static str> {
    BANDS
        .iter()
        .find(|(_, lo, hi)| (*lo..=*hi).contains(&hz))
        .map(|(name, _, _)| *name)
}

/// A band name in ADIF's own letter case, such as `20m` for `20M`.
pub fn canonical_band(text: &str) -> Option<&'static str> {
    let t = text.trim();
    BANDS
        .iter()
        .find(|(name, _, _)| name.eq_ignore_ascii_case(t))
        .map(|(name, _, _)| *name)
}

/// ADIF modes and the submodes that belong to each.
pub const MODES: &[(&str, &[&str])] = &[
    ("AM", &[]),
    ("ARDOP", &[]),
    ("ATV", &[]),
    ("CHIP", &["CHIP64", "CHIP128"]),
    ("CLO", &[]),
    ("CONTESTI", &[]),
    ("CW", &["PCW"]),
    ("DIGITALVOICE", &["C4FM", "DMR", "DSTAR", "FREEDV", "M17"]),
    (
        "DOMINO",
        &[
            "DOM-M", "DOM4", "DOM5", "DOM8", "DOM11", "DOM16", "DOM22", "DOM44", "DOM88",
            "DOMINOEX", "DOMINOF",
        ],
    ),
    (
        "DYNAMIC",
        &["VARA HF", "VARA SATELLITE", "VARA FM 1200", "VARA FM 9600"],
    ),
    ("FAX", &[]),
    ("FM", &[]),
    ("FSK441", &[]),
    ("FT8", &[]),
    (
        "HELL",
        &[
            "FMHELL", "FSKHELL", "HELL80", "HELLX5", "HELLX9", "HFSK", "PSKHELL", "SLOWHELL",
        ],
    ),
    ("ISCAT", &["ISCAT-A", "ISCAT-B"]),
    (
        "JT4",
        &["JT4A", "JT4B", "JT4C", "JT4D", "JT4E", "JT4F", "JT4G"],
    ),
    (
        "JT9",
        &[
            "JT9-1",
            "JT9-2",
            "JT9-5",
            "JT9-10",
            "JT9-30",
            "JT9A",
            "JT9B",
            "JT9C",
            "JT9D",
            "JT9E",
            "JT9E FAST",
            "JT9F",
            "JT9F FAST",
            "JT9G",
            "JT9G FAST",
            "JT9H",
            "JT9H FAST",
        ],
    ),
    ("JT44", &[]),
    ("JT65", &["JT65A", "JT65B", "JT65B2", "JT65C", "JT65C2"]),
    (
        "MFSK",
        &[
            "FSQCALL", "FST4", "FST4W", "FT4", "JS8", "JTMS", "MFSK4", "MFSK8", "MFSK11", "MFSK16",
            "MFSK22", "MFSK31", "MFSK32", "MFSK64", "MFSK64L", "MFSK128", "MFSK128L", "Q65",
        ],
    ),
    ("MSK144", &[]),
    ("MT63", &[]),
    (
        "OLIVIA",
        &[
            "OLIVIA 4/125",
            "OLIVIA 4/250",
            "OLIVIA 8/250",
            "OLIVIA 8/500",
            "OLIVIA 16/500",
            "OLIVIA 16/1000",
            "OLIVIA 32/1000",
        ],
    ),
    ("OPERA", &["OPERA-BEACON", "OPERA-QSO"]),
    ("PAC", &["PAC2", "PAC3", "PAC4"]),
    ("PAX", &["PAX2"]),
    ("PKT", &[]),
    (
        "PSK",
        &[
            "8PSK125",
            "8PSK125F",
            "8PSK125FL",
            "8PSK250",
            "8PSK250F",
            "8PSK250FL",
            "8PSK500",
            "8PSK500F",
            "8PSK1000",
            "8PSK1000F",
            "8PSK1200F",
            "FSK31",
            "PSK10",
            "PSK31",
            "PSK63",
            "PSK63F",
            "PSK63RC4",
            "PSK63RC5",
            "PSK63RC10",
            "PSK63RC20",
            "PSK63RC32",
            "PSK125",
            "PSK125C12",
            "PSK125R",
            "PSK125RC10",
            "PSK125RC12",
            "PSK125RC16",
            "PSK125RC4",
            "PSK125RC5",
            "PSK250",
            "PSK250C6",
            "PSK250R",
            "PSK250RC2",
            "PSK250RC3",
            "PSK250RC5",
            "PSK250RC6",
            "PSK250RC7",
            "PSK500",
            "PSK500C2",
            "PSK500C4",
            "PSK500R",
            "PSK500RC2",
            "PSK500RC3",
            "PSK500RC4",
            "PSK800C2",
            "PSK800RC2",
            "PSK1000",
            "PSK1000C2",
            "PSK1000R",
            "PSK1000RC2",
            "PSKAM10",
            "PSKAM31",
            "PSKAM50",
            "PSKFEC31",
            "QPSK31",
            "QPSK63",
            "QPSK125",
            "QPSK250",
            "QPSK500",
            "SIM31",
        ],
    ),
    ("Q15", &[]),
    ("QRA64", &["QRA64A", "QRA64B", "QRA64C", "QRA64D", "QRA64E"]),
    ("ROS", &["ROS-EME", "ROS-HF", "ROS-MF"]),
    ("RTTY", &["ASCI"]),
    ("RTTYM", &[]),
    ("SSB", &["LSB", "USB"]),
    ("SSTV", &[]),
    ("T10", &[]),
    (
        "THOR",
        &[
            "THOR-M", "THOR4", "THOR5", "THOR8", "THOR11", "THOR16", "THOR22", "THOR25X4",
            "THOR50X1", "THOR50X2", "THOR100",
        ],
    ),
    (
        "THRB",
        &[
            "THRBX", "THRBX1", "THRBX2", "THRBX4", "THROB1", "THROB2", "THROB4",
        ],
    ),
    ("TOR", &["AMTORFEC", "GTOR", "NAVTEX", "SITORB"]),
    ("V4", &[]),
    ("VOI", &[]),
    ("WINMOR", &[]),
    ("WSPR", &[]),
];

/// A mode and submode after normalizing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModePair {
    pub mode: String,
    pub submode: Option<String>,
    /// True when the result differs from the input other than by letter case
    /// (for example `FT4` moved from `MODE` to `SUBMODE`).
    pub moved: bool,
    /// True when the mode isn't in the ADIF list. It is kept as written.
    pub unknown: bool,
}

fn find_mode(t: &str) -> Option<&'static str> {
    MODES
        .iter()
        .find(|(m, _)| m.eq_ignore_ascii_case(t))
        .map(|(m, _)| *m)
}

fn find_submode(t: &str) -> Option<(&'static str, &'static str)> {
    MODES.iter().find_map(|(m, subs)| {
        subs.iter()
            .find(|s| s.eq_ignore_ascii_case(t))
            .map(|s| (*m, *s))
    })
}

/// Normalizes `MODE` and `SUBMODE` the ADIF way.
///
/// A submode written in `MODE` moves to `SUBMODE` under its mode: `FT4`
/// becomes `MFSK` / `FT4`, and `USB` becomes `SSB` / `USB`. Known values take
/// ADIF's letter case. Unknown values are kept as written.
pub fn normalize_mode(mode: &str, submode: Option<&str>) -> ModePair {
    let mode_t = mode.trim();
    let sub_t = submode.map(str::trim).filter(|s| !s.is_empty());
    let canon_sub = |s: &str| {
        find_submode(s)
            .map(|(_, c)| c.to_string())
            .unwrap_or_else(|| s.to_string())
    };

    if let Some(m) = find_mode(mode_t) {
        return ModePair {
            mode: m.to_string(),
            submode: sub_t.map(canon_sub),
            moved: false,
            unknown: false,
        };
    }
    if let Some((parent, sub)) = find_submode(mode_t) {
        // MODE holds a submode. Keep an explicit SUBMODE if one was given.
        return ModePair {
            mode: parent.to_string(),
            submode: Some(sub_t.map(canon_sub).unwrap_or_else(|| sub.to_string())),
            moved: true,
            unknown: false,
        };
    }
    ModePair {
        mode: mode_t.to_string(),
        submode: sub_t.map(canon_sub),
        moved: false,
        unknown: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_from_freq() {
        assert_eq!(band_for_freq(14_074_000), Some("20m"));
        assert_eq!(band_for_freq(7_000_000), Some("40m"));
        assert_eq!(band_for_freq(54_000_000), Some("6m"));
        assert_eq!(band_for_freq(54_000_001), Some("5m"));
        assert_eq!(band_for_freq(144_174_000), Some("2m"));
        assert_eq!(band_for_freq(10_368_100_000), Some("3cm"));
        assert_eq!(band_for_freq(11_000_000), None);
    }

    #[test]
    fn band_case() {
        assert_eq!(canonical_band("20M"), Some("20m"));
        assert_eq!(canonical_band("70CM"), Some("70cm"));
        assert_eq!(canonical_band("SUBMM"), Some("submm"));
        assert_eq!(canonical_band("11m"), None);
    }

    #[test]
    fn mode_written_as_submode() {
        let p = normalize_mode("FT4", None);
        assert_eq!(
            (p.mode.as_str(), p.submode.as_deref()),
            ("MFSK", Some("FT4"))
        );
        assert!(p.moved);
        let p = normalize_mode("usb", None);
        assert_eq!(
            (p.mode.as_str(), p.submode.as_deref()),
            ("SSB", Some("USB"))
        );
        let p = normalize_mode("JS8", Some(""));
        assert_eq!(
            (p.mode.as_str(), p.submode.as_deref()),
            ("MFSK", Some("JS8"))
        );
    }

    #[test]
    fn ft8_is_its_own_mode() {
        let p = normalize_mode("ft8", None);
        assert_eq!((p.mode.as_str(), p.submode.as_deref()), ("FT8", None));
        assert!(!p.moved);
    }

    #[test]
    fn proper_mode_and_submode_kept() {
        let p = normalize_mode("MFSK", Some("ft4"));
        assert_eq!(
            (p.mode.as_str(), p.submode.as_deref()),
            ("MFSK", Some("FT4"))
        );
        assert!(!p.moved);
    }

    #[test]
    fn unknown_mode_kept_as_written() {
        let p = normalize_mode("FOO42", Some("bar"));
        assert_eq!(
            (p.mode.as_str(), p.submode.as_deref()),
            ("FOO42", Some("bar"))
        );
        assert!(p.unknown);
    }

    #[test]
    fn every_submode_belongs_to_one_mode() {
        let mut seen = std::collections::HashSet::new();
        for (m, subs) in MODES {
            assert!(find_submode(m).is_none(), "{m} is both mode and submode");
            for s in *subs {
                assert!(seen.insert(s.to_ascii_uppercase()), "{s} listed twice");
            }
        }
    }
}
