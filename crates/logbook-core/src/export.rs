//! ADIF export, of the whole log or a range of dates.

use crate::adif::{format_freq_mhz, write_header, write_record, Field};
use crate::import::convert::{split_unix, ID_FIELD};
use crate::store::fields::{column, COLUMNS};
use crate::store::{Log, Qso, Result};

fn time_parts(secs: &str) -> Option<(String, String)> {
    let s: i64 = secs.parse().ok()?;
    let (date, tod) = split_unix(s);
    Some((
        date,
        format!("{:02}{:02}{:02}", tod / 3600, tod / 60 % 60, tod % 60),
    ))
}

/// A QSO as ADIF fields: every known field, every extra field, and the app's
/// own ID.
pub fn qso_to_fields(q: &Qso) -> Vec<Field> {
    let mut out = Vec::new();
    let mut push = |name: &str, value: &str| {
        if !value.is_empty() {
            out.push(Field::new(name, value));
        }
    };
    let get = |k: &str| q.get(k);

    for k in ["station_call", "operator", "call"] {
        if let (Some(v), Some(a)) = (get(k), column(k).and_then(|c| c.adif)) {
            push(a, v);
        }
    }
    if let Some((d, t)) = get("start_utc").and_then(time_parts) {
        push("QSO_DATE", &d);
        push("TIME_ON", &t);
    }
    if let Some((d, t)) = get("end_utc").and_then(time_parts) {
        push("QSO_DATE_OFF", &d);
        push("TIME_OFF", &t);
    }
    if let Some(v) = get("band") {
        push("BAND", v);
    }
    if let Some(hz) = get("freq_hz").and_then(|v| v.parse::<u64>().ok()) {
        push("FREQ", &format_freq_mhz(hz));
    }
    for k in ["mode", "submode"] {
        if let Some(v) = get(k) {
            push(&k.to_uppercase(), v);
        }
    }
    const DONE: &[&str] = &[
        "station_call",
        "operator",
        "call",
        "start_utc",
        "end_utc",
        "band",
        "freq_hz",
        "mode",
        "submode",
        "session_id",
        "deleted",
    ];
    for c in COLUMNS {
        if DONE.contains(&c.key) {
            continue;
        }
        if let (Some(v), Some(a)) = (get(c.key), c.adif) {
            push(a, v);
        }
    }
    // Extras: every field key that isn't a column. BTreeMap order is stable.
    for (k, v) in &q.fields {
        if column(k).is_none() {
            push(k, v);
        }
    }
    push(ID_FIELD, &q.id);
    out
}

/// Writes the whole log (not deleted QSOs) as ADIF text.
pub async fn export_log(log: &Log) -> Result<String> {
    Ok(export_between(log, None, None).await?.0)
}

/// Writes the QSOs that started from `from_utc` up to but not including
/// `to_utc` (Unix seconds) as ADIF text, with how many there are. A missing
/// end is open.
pub async fn export_between(
    log: &Log,
    from_utc: Option<i64>,
    to_utc: Option<i64>,
) -> Result<(String, usize)> {
    let qsos = log.qsos_between(from_utc, to_utc).await?;
    let mut out = String::with_capacity(qsos.len() * 300 + 200);
    write_header(&mut out, &[], crate::version());
    for q in &qsos {
        write_record(&mut out, &qso_to_fields(q));
    }
    Ok((out, qsos.len()))
}
