//! Conversions between ADIF text values and the log's own types.
//!
//! Frequencies use decimal string arithmetic only: never floating point.

/// A frequency read from ADIF MHz text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frequency {
    /// Whole hertz.
    pub hz: u64,
    /// True when the text had digits finer than 1 Hz and was rounded.
    pub rounded: bool,
}

/// Parses an ADIF frequency in MHz, such as `14.074` or `7`, into whole hertz.
///
/// Digits finer than 1 Hz are rounded to the nearest hertz, half away from
/// zero. A comma is accepted as the decimal mark, because some programs write
/// one. Returns `None` for anything that isn't a plain non-negative number.
pub fn parse_freq_mhz(text: &str) -> Option<Frequency> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let (int_part, frac_part) = match t.find(['.', ',']) {
        Some(i) => (&t[..i], &t[i + 1..]),
        None => (t, ""),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return None;
    }
    if !int_part.bytes().all(|b| b.is_ascii_digit())
        || !frac_part.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let int_trimmed = int_part.trim_start_matches('0');
    // 10^13 MHz is far beyond any radio frequency; refuse rather than overflow.
    if int_trimmed.len() > 12 {
        return None;
    }
    let mhz: u64 = if int_trimmed.is_empty() {
        0
    } else {
        int_trimmed.parse().ok()?
    };
    let mut hz = mhz * 1_000_000;
    let frac = frac_part.as_bytes();
    let mut micro: u64 = 0;
    for i in 0..6 {
        let d = frac.get(i).map(|b| (b - b'0') as u64).unwrap_or(0);
        micro = micro * 10 + d;
    }
    hz += micro;
    let rest = if frac.len() > 6 { &frac[6..] } else { &[][..] };
    let rounded = rest.iter().any(|&b| b != b'0');
    if rest.first().is_some_and(|&b| b >= b'5') {
        hz += 1;
    }
    Some(Frequency { hz, rounded })
}

/// Writes whole hertz as ADIF MHz text, without trailing zeros: `14074000`
/// becomes `14.074`.
pub fn format_freq_mhz(hz: u64) -> String {
    let mhz = hz / 1_000_000;
    let rest = hz % 1_000_000;
    if rest == 0 {
        return mhz.to_string();
    }
    let frac = format!("{rest:06}");
    format!("{mhz}.{}", frac.trim_end_matches('0'))
}

/// A UTC time of day read from ADIF `TIME_ON` or `TIME_OFF`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// True when the text had only four digits (no seconds).
    pub had_seconds: bool,
}

impl TimeOfDay {
    /// Seconds since 00:00.
    pub fn seconds_of_day(&self) -> u32 {
        self.hour as u32 * 3600 + self.minute as u32 * 60 + self.second as u32
    }

    /// Six-digit ADIF form, `HHMMSS`.
    pub fn to_adif(&self) -> String {
        format!("{:02}{:02}{:02}", self.hour, self.minute, self.second)
    }
}

/// Parses ADIF time `HHMM` or `HHMMSS`. A four-digit time counts as `:00`.
pub fn parse_time(text: &str) -> Option<TimeOfDay> {
    let t = text.trim();
    if !(t.len() == 4 || t.len() == 6) || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = |i: usize| t[i..i + 2].parse::<u8>().ok();
    let hour = n(0)?;
    let minute = n(2)?;
    let (second, had_seconds) = if t.len() == 6 {
        (n(4)?, true)
    } else {
        (0, false)
    };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(TimeOfDay {
        hour,
        minute,
        second,
        had_seconds,
    })
}

/// A date read from ADIF `QSO_DATE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

impl Date {
    /// Eight-digit ADIF form, `YYYYMMDD`.
    pub fn to_adif(&self) -> String {
        format!("{:04}{:02}{:02}", self.year, self.month, self.day)
    }

    /// Days since 1970-01-01 (proleptic Gregorian).
    pub fn days_since_epoch(&self) -> i64 {
        // Howard Hinnant's days_from_civil.
        let y = self.year as i64 - if self.month <= 2 { 1 } else { 0 };
        let m = self.month as i64;
        let d = self.day as i64;
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    }
}

fn is_leap(y: u16) -> bool {
    (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400)
}

/// Parses ADIF date `YYYYMMDD`. ADIF allows years from 1930.
pub fn parse_date(text: &str) -> Option<Date> {
    let t = text.trim();
    if t.len() != 8 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: u16 = t[0..4].parse().ok()?;
    let month: u8 = t[4..6].parse().ok()?;
    let day: u8 = t[6..8].parse().ok()?;
    if year < 1930 || !(1..=12).contains(&month) || day == 0 {
        return None;
    }
    let max = match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day > max {
        return None;
    }
    Some(Date { year, month, day })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freq_parses_with_decimal_arithmetic() {
        assert_eq!(parse_freq_mhz("14.074").unwrap().hz, 14_074_000);
        assert_eq!(parse_freq_mhz("7").unwrap().hz, 7_000_000);
        assert_eq!(parse_freq_mhz("0.1375").unwrap().hz, 137_500);
        assert_eq!(parse_freq_mhz(".5").unwrap().hz, 500_000);
        assert_eq!(parse_freq_mhz("10368.100").unwrap().hz, 10_368_100_000);
        assert_eq!(parse_freq_mhz(" 3,573 ").unwrap().hz, 3_573_000);
        // A value that floating point gets wrong: 14.0705 * 1e6 = 14070499.999…
        assert_eq!(parse_freq_mhz("14.0705").unwrap().hz, 14_070_500);
        assert_eq!(parse_freq_mhz("28.0749999").unwrap().hz, 28_075_000);
    }

    #[test]
    fn freq_rounds_sub_hertz_to_nearest() {
        let f = parse_freq_mhz("14.07456789").unwrap();
        assert_eq!(f.hz, 14_074_568);
        assert!(f.rounded);
        let f = parse_freq_mhz("14.0745674").unwrap();
        assert_eq!(f.hz, 14_074_567);
        assert!(f.rounded);
        let f = parse_freq_mhz("14.0745670000").unwrap();
        assert_eq!(f.hz, 14_074_567);
        assert!(!f.rounded, "trailing zeros are not rounding");
    }

    #[test]
    fn freq_rejects_junk() {
        for bad in [
            "",
            " ",
            ".",
            "14.07.4",
            "-14.074",
            "14MHz",
            "1e6",
            "99999999999999",
        ] {
            assert!(parse_freq_mhz(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn freq_formats_without_trailing_zeros() {
        assert_eq!(format_freq_mhz(14_074_000), "14.074");
        assert_eq!(format_freq_mhz(7_000_000), "7");
        assert_eq!(format_freq_mhz(137_500), "0.1375");
        assert_eq!(format_freq_mhz(14_074_568), "14.074568");
    }

    #[test]
    fn time_on_with_four_or_six_digits() {
        let t = parse_time("1234").unwrap();
        assert_eq!(
            (t.hour, t.minute, t.second, t.had_seconds),
            (12, 34, 0, false)
        );
        assert_eq!(t.to_adif(), "123400");
        let t = parse_time("235959").unwrap();
        assert_eq!(
            (t.hour, t.minute, t.second, t.had_seconds),
            (23, 59, 59, true)
        );
        for bad in [
            "", "123", "12345", "2400", "1260", "123460", "12:34", "abcd",
        ] {
            assert!(parse_time(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn dates() {
        let d = parse_date("20261221").unwrap();
        assert_eq!((d.year, d.month, d.day), (2026, 12, 21));
        assert!(parse_date("20240229").is_some());
        assert!(parse_date("20250229").is_none());
        assert!(parse_date("19291231").is_none());
        assert!(parse_date("2026122").is_none());
        assert_eq!(parse_date("19700101").unwrap().days_since_epoch(), 0);
        assert_eq!(parse_date("20000301").unwrap().days_since_epoch(), 11017);
    }
}
