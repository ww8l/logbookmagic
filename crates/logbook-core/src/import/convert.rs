//! Turns an ADIF record into log field values, and works out its QSO ID.

use crate::adif::{
    band_for_freq, canonical_band, normalize_mode, parse_date, parse_freq_mhz, parse_time, Record,
};
use crate::store::fields::{column_for_adif, CONVERTED_ADIF};
use crate::store::{Service, SERVICES};

/// The ADIF field carrying this app's own QSO ID.
pub const ID_FIELD: &str = "APP_LOGBOOKMAGIC_ID";

/// Namespace for version 5 QSO IDs. Fixed forever: changing it would give
/// every QSO a new ID.
pub const ID_NAMESPACE: uuid::Uuid = uuid::uuid!("6b0f3c2e-8a4d-5e71-9c36-1d2b7a40e958");

/// A tidy-up made while reading, allowed by the lossless test and listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Normalization {
    /// `FT4` in `MODE` became `MFSK` / `FT4`.
    SubmodeMoved,
    /// Mode or band written in ADIF's letter case.
    EnumCase,
    /// A four-digit time gained `00` seconds.
    SecondsAdded,
    /// A missing band filled from the frequency.
    BandFromFreq,
    /// A frequency finer than 1 Hz rounded.
    FreqRounded,
    /// No station call in the record; the one chosen for the file was used.
    StationCallSupplied,
    /// Station call taken from `OPERATOR`.
    StationCallFromOperator,
}

impl Normalization {
    pub fn describe(self) -> &'static str {
        match self {
            Normalization::SubmodeMoved => "Submode written in MODE moved to SUBMODE",
            Normalization::EnumCase => "Band or mode written in ADIF letter case",
            Normalization::SecondsAdded => "Four-digit time given 00 seconds",
            Normalization::BandFromFreq => "Missing band filled from the frequency",
            Normalization::FreqRounded => "Frequency rounded to the nearest hertz",
            Normalization::StationCallSupplied => "Station call supplied for the file",
            Normalization::StationCallFromOperator => "Station call taken from OPERATOR",
        }
    }
}

/// One record, converted.
#[derive(Debug, Clone, Default)]
pub struct Converted {
    /// Field keys (columns and extras) and values, ready for the log.
    pub values: Vec<(String, String)>,
    pub station_call: Option<String>,
    pub call: Option<String>,
    pub start_utc: Option<i64>,
    pub band: Option<String>,
    pub mode: Option<String>,
    pub submode: Option<String>,
    pub park: Option<String>,
    /// `APP_LOGBOOKMAGIC_ID`, if the record carried a valid one.
    pub app_id: Option<String>,
    pub normalizations: Vec<Normalization>,
    /// Things that could not be read as expected. The data is still kept.
    pub problems: Vec<String>,
    /// Services the record says it was already sent to.
    pub already_sent: Vec<Service>,
    /// 0 for a record's first appearance in a file. A later record in the
    /// same file with the same ID but different details is kept as its own
    /// QSO: it gets 1, 2, … and an ID of its own.
    pub repeat: usize,
}

impl Converted {
    fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        if let Some(slot) = self.values.iter_mut().find(|(k, _)| k == key) {
            slot.1 = value;
        } else {
            self.values.push((key.to_string(), value));
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Fills the station call when the record has none.
    pub fn supply_station_call(&mut self, call: &str) {
        if self.station_call.is_none() {
            self.station_call = Some(call.to_string());
            self.set("station_call", call);
            self.normalizations.push(Normalization::StationCallSupplied);
        }
    }

    /// The version 5 UUID made from the normalized station call, worked call,
    /// start time (with seconds), band, mode and submode.
    pub fn derived_id(&self) -> String {
        let start = self.start_utc.map(format_start).unwrap_or_default();
        let mut name = format!(
            "{}|{}|{}|{}|{}|{}",
            self.station_call
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_uppercase(),
            self.call.as_deref().unwrap_or("").trim().to_uppercase(),
            start,
            self.band.as_deref().unwrap_or("").to_lowercase(),
            self.mode.as_deref().unwrap_or("").to_uppercase(),
            self.submode.as_deref().unwrap_or("").to_uppercase(),
        );
        if self.repeat > 0 {
            name.push_str(&format!("|#{}", self.repeat));
        }
        uuid::Uuid::new_v5(&ID_NAMESPACE, name.as_bytes()).to_string()
    }

    /// The record's ID: its own `APP_LOGBOOKMAGIC_ID`, or the derived one.
    /// A repeat within one file always uses the derived ID, so it can't
    /// collide with the record it repeats.
    pub fn id(&self) -> String {
        match &self.app_id {
            Some(id) if self.repeat == 0 => id.clone(),
            _ => self.derived_id(),
        }
    }

    /// True if both records give some field different values.
    pub fn conflicts_with(&self, other: &Converted) -> bool {
        self.values
            .iter()
            .any(|(k, v)| other.get(k).is_some_and(|o| o != v))
    }
}

/// `YYYYMMDDTHHMMSSZ` for a Unix time.
pub fn format_start(secs: i64) -> String {
    let (date, tod) = split_unix(secs);
    format!(
        "{}T{:02}{:02}{:02}Z",
        date,
        tod / 3600,
        tod / 60 % 60,
        tod % 60
    )
}

/// A Unix time as an ADIF date and seconds of the day.
pub fn split_unix(secs: i64) -> (String, i64) {
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (format!("{y:04}{m:02}{d:02}"), tod)
}

/// Converts one ADIF record.
pub fn convert(record: &Record) -> Converted {
    let mut c = Converted::default();
    let get = |n: &str| record.get(n).filter(|v| !v.trim().is_empty());

    // Fields with their own column, and extras. First value of a name wins;
    // repeats are reported and stay in the original record.
    let mut seen: Vec<&str> = Vec::new();
    for f in &record.fields {
        if f.value.is_empty() {
            continue;
        }
        if seen.contains(&f.name.as_str()) {
            c.problems.push(format!(
                "{} appears more than once; the extra value is kept only in the original record",
                f.name
            ));
            continue;
        }
        seen.push(&f.name);
        if CONVERTED_ADIF.contains(&f.name.as_str())
            || matches!(f.name.as_str(), "BAND" | "MODE" | "SUBMODE")
        {
            continue; // handled below
        }
        if f.name == ID_FIELD {
            match uuid::Uuid::parse_str(f.value.trim()) {
                Ok(u) => c.app_id = Some(u.to_string()),
                Err(_) => {
                    c.problems
                        .push(format!("{ID_FIELD} is not a valid ID; a new one is made"));
                }
            }
            continue;
        }
        match column_for_adif(&f.name) {
            Some(col) => c.set(col.key, f.value.clone()),
            None => c.set(&f.name, f.value.clone()),
        }
    }

    // Station call: STATION_CALLSIGN, then OPERATOR.
    c.station_call = get("STATION_CALLSIGN").map(str::to_string);
    if c.station_call.is_none() {
        if let Some(op) = get("OPERATOR") {
            c.station_call = Some(op.to_string());
            c.set("station_call", op);
            c.normalizations
                .push(Normalization::StationCallFromOperator);
        }
    }
    c.call = get("CALL").map(str::to_string);
    c.park = get("POTA_REF").map(str::to_string);

    // Start: QSO_DATE + TIME_ON.
    let date = get("QSO_DATE");
    let time_on = get("TIME_ON");
    match (date.and_then(parse_date), time_on.and_then(parse_time)) {
        (Some(d), Some(t)) => {
            let s = d.days_since_epoch() * 86_400 + t.seconds_of_day() as i64;
            c.start_utc = Some(s);
            c.set("start_utc", s.to_string());
            if !t.had_seconds {
                c.normalizations.push(Normalization::SecondsAdded);
            }
        }
        _ => {
            if date.is_none() || time_on.is_none() {
                c.problems
                    .push("No date or time on; the QSO can't be matched".into());
            } else {
                c.problems
                    .push("Date or time on can't be read; kept as written".into());
            }
            for (n, v) in [("QSO_DATE", date), ("TIME_ON", time_on)] {
                if let Some(v) = v {
                    c.set(n, v);
                }
            }
        }
    }

    // End: QSO_DATE_OFF (or QSO_DATE) + TIME_OFF.
    let date_off = get("QSO_DATE_OFF");
    if let Some(time_off) = get("TIME_OFF") {
        let d = date_off.or(date).and_then(parse_date);
        match (d, parse_time(time_off)) {
            (Some(d), Some(t)) => {
                let mut e = d.days_since_epoch() * 86_400 + t.seconds_of_day() as i64;
                // No end date and the end time is earlier: it ran past midnight.
                if date_off.is_none() {
                    if let Some(s) = c.start_utc {
                        if e < s {
                            e += 86_400;
                        }
                    }
                }
                c.set("end_utc", e.to_string());
                if !t.had_seconds {
                    c.normalizations.push(Normalization::SecondsAdded);
                }
            }
            _ => {
                c.problems
                    .push("Date or time off can't be read; kept as written".into());
                c.set("TIME_OFF", time_off);
                if let Some(v) = date_off {
                    c.set("QSO_DATE_OFF", v);
                }
            }
        }
    } else if let Some(v) = date_off {
        c.set("QSO_DATE_OFF", v);
    }

    // Frequency.
    let mut freq_hz = None;
    if let Some(f) = get("FREQ") {
        match parse_freq_mhz(f) {
            Some(fq) => {
                freq_hz = Some(fq.hz);
                c.set("freq_hz", fq.hz.to_string());
                if fq.rounded {
                    c.normalizations.push(Normalization::FreqRounded);
                }
            }
            None => {
                c.problems
                    .push(format!("FREQ {f:?} can't be read; kept as written"));
                c.set("FREQ", f);
            }
        }
    }

    // Band.
    match get("BAND") {
        Some(b) => {
            let band = match canonical_band(b) {
                Some(cb) => {
                    if cb != b.trim() {
                        c.normalizations.push(Normalization::EnumCase);
                    }
                    cb.to_string()
                }
                None => {
                    c.problems
                        .push(format!("Band {b:?} isn't an ADIF band; kept as written"));
                    b.to_string()
                }
            };
            c.set("band", band.clone());
            c.band = Some(band);
        }
        None => {
            if let Some(b) = freq_hz.and_then(band_for_freq) {
                c.set("band", b);
                c.band = Some(b.to_string());
                c.normalizations.push(Normalization::BandFromFreq);
            }
        }
    }

    // Mode and submode.
    let submode = get("SUBMODE");
    if let Some(m) = get("MODE") {
        let p = normalize_mode(m, submode);
        if p.moved {
            c.normalizations.push(Normalization::SubmodeMoved);
        } else if p.mode != m.trim()
            || submode.is_some_and(|s| Some(s.trim()) != p.submode.as_deref())
        {
            c.normalizations.push(Normalization::EnumCase);
        }
        if p.unknown {
            c.problems
                .push(format!("Mode {m:?} isn't an ADIF mode; kept as written"));
        }
        c.set("mode", p.mode.clone());
        c.mode = Some(p.mode);
        if let Some(s) = p.submode {
            c.set("submode", s.clone());
            c.submode = Some(s);
        }
    } else if let Some(s) = submode {
        c.set("submode", s);
        c.submode = Some(s.to_string());
    }

    // Already sent to a service?
    for s in SERVICES {
        if get(s.sent_field()).is_some_and(|v| v.trim().eq_ignore_ascii_case("Y")) {
            c.already_sent.push(s);
        }
    }
    c.normalizations.sort();
    c.normalizations.dedup();
    c
}

/// The mode as duplicate matching sees it: USB, LSB and SSB are the same.
pub fn mode_key(mode: Option<&str>, submode: Option<&str>) -> String {
    let m = mode.unwrap_or("").to_uppercase();
    if m == "SSB" {
        return m;
    }
    format!("{m}/{}", submode.unwrap_or("").to_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adif::parse;

    fn conv(s: &str) -> Converted {
        convert(&parse(s.as_bytes()).records[0])
    }

    #[test]
    fn unix_dates() {
        assert_eq!(split_unix(0), ("19700101".into(), 0));
        assert_eq!(format_start(1_798_160_400), "20261225T010000Z");
        let d = crate::adif::parse_date("20261225").unwrap();
        assert_eq!(d.days_since_epoch() * 86_400 + 3600, 1_798_160_400);
    }

    #[test]
    fn basic_conversion() {
        let c = conv(
            "<STATION_CALLSIGN:4>WW8L<CALL:5>K9ZZZ<QSO_DATE:8>20261225<TIME_ON:4>0100\
            <FREQ:6>14.074<MODE:3>FT8<NAME:3>Bob<APP_X:1>y<EOR>",
        );
        assert_eq!(c.get("station_call"), Some("WW8L"));
        assert_eq!(c.get("start_utc"), Some("1798160400"));
        assert_eq!(c.get("freq_hz"), Some("14074000"));
        assert_eq!(c.get("band"), Some("20m"));
        assert_eq!(c.get("name"), Some("Bob"));
        assert_eq!(c.get("APP_X"), Some("y"));
        assert_eq!(
            c.normalizations,
            [Normalization::SecondsAdded, Normalization::BandFromFreq]
        );
        assert!(c.problems.is_empty());
    }

    #[test]
    fn id_ignores_spelling_differences() {
        let a = conv("<STATION_CALLSIGN:4>ww8l<CALL:5>k9zzz<QSO_DATE:8>20261225<TIME_ON:4>0100<BAND:3>20M<MODE:3>USB<EOR>");
        let b = conv("<STATION_CALLSIGN:4>WW8L<CALL:5>K9ZZZ<QSO_DATE:8>20261225<TIME_ON:6>010000<FREQ:6>14.250<MODE:3>SSB<SUBMODE:3>USB<EOR>");
        assert_eq!(a.derived_id(), b.derived_id());
        let c = conv("<STATION_CALLSIGN:4>WW8L<CALL:5>K9ZZZ<QSO_DATE:8>20261225<TIME_ON:6>010001<BAND:3>20m<MODE:3>USB<EOR>");
        assert_ne!(a.derived_id(), c.derived_id(), "seconds count");
    }

    #[test]
    fn own_id_is_kept() {
        let c =
            conv("<CALL:5>K9ZZZ<APP_LOGBOOKMAGIC_ID:36>6f1c2a3b-0000-5000-8000-000000000001<EOR>");
        assert_eq!(c.id(), "6f1c2a3b-0000-5000-8000-000000000001");
    }

    #[test]
    fn station_call_from_operator() {
        let c = conv("<OPERATOR:4>WW8L<CALL:5>K9ZZZ<EOR>");
        assert_eq!(c.station_call.as_deref(), Some("WW8L"));
        assert_eq!(c.get("operator"), Some("WW8L"));
        assert!(c
            .normalizations
            .contains(&Normalization::StationCallFromOperator));
    }

    #[test]
    fn end_past_midnight() {
        let c = conv("<CALL:5>K9ZZZ<QSO_DATE:8>20261225<TIME_ON:4>2359<TIME_OFF:4>0001<EOR>");
        let s: i64 = c.get("start_utc").unwrap().parse().unwrap();
        let e: i64 = c.get("end_utc").unwrap().parse().unwrap();
        assert_eq!(e - s, 120);
    }

    #[test]
    fn unreadable_values_are_kept_as_written() {
        let c = conv("<CALL:5>K9ZZZ<QSO_DATE:10>2026-12-25<TIME_ON:4>0100<FREQ:3>abc<EOR>");
        assert_eq!(c.get("QSO_DATE"), Some("2026-12-25"));
        assert_eq!(c.get("TIME_ON"), Some("0100"));
        assert_eq!(c.get("FREQ"), Some("abc"));
        assert_eq!(c.start_utc, None);
        assert_eq!(c.problems.len(), 2);
    }

    #[test]
    fn already_sent_flags() {
        let c = conv(
            "<CALL:5>K9ZZZ<LOTW_QSL_SENT:1>Y<QRZCOM_QSO_UPLOAD_STATUS:1>N<EQSL_QSL_SENT:1>y<EOR>",
        );
        assert_eq!(c.already_sent, [Service::Lotw, Service::Eqsl]);
        assert_eq!(
            c.get("LOTW_QSL_SENT"),
            Some("Y"),
            "the field itself is kept"
        );
    }

    #[test]
    fn ssb_family_matches() {
        assert_eq!(
            mode_key(Some("SSB"), Some("USB")),
            mode_key(Some("SSB"), Some("LSB"))
        );
        assert_ne!(
            mode_key(Some("MFSK"), Some("FT4")),
            mode_key(Some("FT8"), None)
        );
    }
}
