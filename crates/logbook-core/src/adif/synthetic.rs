//! Made-up logs for tests and timing runs. Every call and name is invented.

use super::reader::Field;
use super::writer::{write_header, write_record};

/// A small deterministic random-number generator, so runs repeat exactly.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[(self.next() % items.len() as u64) as usize]
    }
}

/// Writes an ADIF file of `count` made-up QSOs with a mix of bands, modes,
/// four- and six-digit times, non-ASCII names and app-defined fields.
pub fn synthetic_log(count: usize) -> String {
    let mut rng = Lcg(0x5757_384c);
    let mut out = String::with_capacity(count * 220);
    write_header(&mut out, &[], "synthetic");
    let prefixes = [
        "K", "N", "W", "AA", "KD", "VE", "G", "DL", "JA", "EA", "OH", "F",
    ];
    let names = [
        "Bob", "Mary Ann", "José", "Jürgen", "Ørjan", "Zoë", "Ken", "太郎",
    ];
    let bands = [
        ("160m", "1.830"),
        ("80m", "3.573"),
        ("40m", "7.074"),
        ("30m", "10.136"),
        ("20m", "14.074"),
        ("17m", "18.100"),
        ("15m", "21.074"),
        ("10m", "28.074"),
    ];
    let modes = [
        ("FT8", None),
        ("CW", None),
        ("SSB", Some("USB")),
        ("MFSK", Some("FT4")),
    ];
    for i in 0..count {
        let call = format!(
            "{}{}{}",
            rng.pick(&prefixes),
            rng.next() % 10,
            ["ZZA", "ZZB", "ZZC", "ZYX", "ZQW"][i % 5]
        );
        let (band, freq) = bands[(rng.next() % bands.len() as u64) as usize];
        let (mode, sub) = modes[(rng.next() % modes.len() as u64) as usize];
        let day = 1 + (i / 300) % 28;
        let month = 1 + (i / 8400) % 12;
        let year = 2000 + (i / 100_800) as u32;
        let secs = (i * 97) % 86_400;
        let time = if i % 3 == 0 {
            format!("{:02}{:02}", secs / 3600, secs / 60 % 60)
        } else {
            format!("{:02}{:02}{:02}", secs / 3600, secs / 60 % 60, secs % 60)
        };
        let mut fields = vec![
            Field::new("STATION_CALLSIGN", "WW8L"),
            Field::new("CALL", &call),
            Field::new("QSO_DATE", &format!("{year:04}{month:02}{day:02}")),
            Field::new("TIME_ON", &time),
            Field::new("BAND", band),
            Field::new("FREQ", freq),
            Field::new("MODE", mode),
            Field::new("RST_SENT", if mode == "CW" { "599" } else { "-10" }),
            Field::new("RST_RCVD", if mode == "CW" { "579" } else { "-15" }),
            Field::new("NAME", rng.pick(&names)),
            Field::new("GRIDSQUARE", "FN31"),
            Field::new("APP_SYNTH_SEQ", &i.to_string()),
        ];
        if let Some(s) = sub {
            fields.push(Field::new("SUBMODE", s));
        }
        if i % 7 == 0 {
            fields.push(Field::new("COMMENT", "Made-up QSO <3 for testing"));
        }
        write_record(&mut out, &fields);
    }
    out
}
