//! The fields a QSO can hold.
//!
//! Fields with a column in `qso` have lower-case keys, such as `call`. Every
//! other ADIF field is an extra, keyed by its upper-case ADIF name, such as
//! `APP_RUMLOG_FLAGS`, and kept in `qso_extra`.

/// How a column's value is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// An integer, such as Unix seconds or hertz.
    Integer,
}

/// A field with its own column in `qso`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Column {
    /// Field key and column name.
    pub key: &'static str,
    /// The ADIF field it comes from, if it maps to exactly one.
    pub adif: Option<&'static str>,
    pub kind: Kind,
}

const fn text(key: &'static str, adif: &'static str) -> Column {
    Column {
        key,
        adif: Some(adif),
        kind: Kind::Text,
    }
}

/// Every column field. `start_utc` comes from `QSO_DATE` + `TIME_ON` and
/// `end_utc` from `QSO_DATE_OFF` + `TIME_OFF`; `freq_hz` from `FREQ` in MHz.
pub const COLUMNS: &[Column] = &[
    text("station_call", "STATION_CALLSIGN"),
    text("operator", "OPERATOR"),
    text("call", "CALL"),
    Column {
        key: "start_utc",
        adif: None,
        kind: Kind::Integer,
    },
    Column {
        key: "end_utc",
        adif: None,
        kind: Kind::Integer,
    },
    Column {
        key: "freq_hz",
        adif: Some("FREQ"),
        kind: Kind::Integer,
    },
    text("band", "BAND"),
    text("mode", "MODE"),
    text("submode", "SUBMODE"),
    text("rst_sent", "RST_SENT"),
    text("rst_rcvd", "RST_RCVD"),
    text("name", "NAME"),
    text("grid", "GRIDSQUARE"),
    text("state", "STATE"),
    text("county", "CNTY"),
    text("country", "COUNTRY"),
    text("cq_zone", "CQZ"),
    text("itu_zone", "ITUZ"),
    text("park", "POTA_REF"),
    text("power", "TX_PWR"),
    text("comment", "COMMENT"),
    Column {
        key: "session_id",
        adif: None,
        kind: Kind::Text,
    },
    Column {
        key: "deleted",
        adif: None,
        kind: Kind::Integer,
    },
];

/// ADIF fields that feed a column through conversion. If a value can't be
/// converted (a date that isn't a date), it is kept as an extra under its own
/// name instead, so nothing is lost.
pub const CONVERTED_ADIF: &[&str] = &["QSO_DATE", "TIME_ON", "QSO_DATE_OFF", "TIME_OFF", "FREQ"];

/// The column with this key.
pub fn column(key: &str) -> Option<&'static Column> {
    COLUMNS.iter().find(|c| c.key == key)
}

/// The column fed by this ADIF field name (any case).
pub fn column_for_adif(name: &str) -> Option<&'static Column> {
    COLUMNS
        .iter()
        .find(|c| c.adif.is_some_and(|a| a.eq_ignore_ascii_case(name)))
}

/// A field key, checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKey<'a> {
    Column(&'static Column),
    /// An ADIF field without a column, by its upper-case name.
    Extra(&'a str),
}

/// Checks a field key. Column keys are lower case; extras are upper-case ADIF
/// names that don't belong to a column.
pub fn field_key(key: &str) -> Option<FieldKey<'_>> {
    if let Some(c) = column(key) {
        return Some(FieldKey::Column(c));
    }
    let is_adif_name = !key.is_empty()
        && key == key.to_ascii_uppercase()
        && key.trim() == key
        && key.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
        && !key
            .bytes()
            .any(|b| matches!(b, b'<' | b'>' | b':' | b',' | b'{' | b'}'));
    if !is_adif_name || (column_for_adif(key).is_some() && !CONVERTED_ADIF.contains(&key)) {
        return None;
    }
    Some(FieldKey::Extra(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert!(matches!(field_key("call"), Some(FieldKey::Column(_))));
        assert!(matches!(
            field_key("APP_X_Y"),
            Some(FieldKey::Extra("APP_X_Y"))
        ));
        assert!(field_key("CALL").is_none(), "use the column key");
        assert!(
            matches!(field_key("TIME_ON"), Some(FieldKey::Extra(_))),
            "kept as an extra only when it can't be converted"
        );
        assert!(field_key("app_x").is_none(), "extras are upper case");
        assert!(field_key("A<B").is_none());
        assert!(field_key("").is_none());
    }
}
