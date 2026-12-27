//! Filling blanks from a call lookup service.
//!
//! The service gives a station's home address, so where the station was is
//! filled in only when nothing suggests it was somewhere else.

pub mod qrz;
mod worker;

pub use worker::{Step, Worker};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Imported contacts are looked up by themselves only if this recent.
pub const AUTO_DAYS: i64 = 7;
/// How long a result is reused.
pub const CACHE_DAYS: i64 = 30;
/// How long "no such call" is believed.
pub const NOT_FOUND_CACHE_DAYS: i64 = 1;

/// Every field a lookup can fill.
pub const FILLED_KEYS: [&str; 7] = [
    "name", "country", "grid", "state", "county", "cq_zone", "itu_zone",
];
/// The ones that say where the station was, beyond its country.
pub const LOCATION_KEYS: [&str; 5] = ["grid", "state", "county", "cq_zone", "itu_zone"];
/// Logged fields that show whether the station was at home.
pub const PLACE_KEYS: [&str; 8] = [
    "park", "grid", "state", "county", "SIG", "SIG_INFO", "SOTA_REF", "WWFF_REF",
];

/// What a service knows about a station, already in the log's own forms.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Station {
    pub name: Option<String>,
    /// DXCC entity name.
    pub country: Option<String>,
    /// Only when it is the station's own grid, not the middle of a state or
    /// country.
    pub grid: Option<String>,
    pub state: Option<String>,
    /// As ADIF writes it: `OH,Franklin`.
    pub county: Option<String>,
    pub cq_zone: Option<String>,
    pub itu_zone: Option<String>,
}

/// Why a lookup didn't work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookupError {
    /// The service can't be reached; try again later.
    Offline(String),
    /// The username or password was turned down.
    Login(String),
    /// The service refuses this user, for at least a day.
    Refused(String),
    /// The saved password has to be read first.
    Locked,
    /// Something else went wrong with this one lookup.
    Service(String),
}

impl fmt::Display for LookupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LookupError::Offline(m) => write!(f, "Can't reach QRZ: {m}"),
            LookupError::Login(m) => write!(f, "QRZ didn't accept the sign-in: {m}"),
            LookupError::Refused(m) => write!(f, "QRZ is refusing this account: {m}"),
            LookupError::Locked => write!(f, "The saved QRZ password is needed"),
            LookupError::Service(m) => write!(f, "QRZ: {m}"),
        }
    }
}

impl std::error::Error for LookupError {}

/// Where a call's form says the station was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Home,
    /// `/P`, `/M` or `/A`: away from home, in the same country.
    SameCountry,
    /// `DL/K9ZZZ`, `K9ZZZ/4`, `K9ZZZ/MM` and anything unrecognized.
    Unknown,
}

fn is_call(part: &str) -> bool {
    part.len() >= 3
        && part.bytes().all(|b| b.is_ascii_alphanumeric())
        && part.bytes().any(|b| b.is_ascii_digit())
        && part.bytes().any(|b| b.is_ascii_alphabetic())
}

/// The call to look up for a logged call, without `/P`, `DL/` and the like.
/// `None` if it isn't a call, or it isn't clear which part is the station.
pub fn lookup_call(call: &str) -> Option<String> {
    let base = crate::logging::base_call(call);
    let upper = call.trim().to_uppercase();
    let same_length = upper
        .split('/')
        .filter(|p| is_call(p) && p.len() == base.len())
        .count();
    (is_call(&base) && same_length == 1).then_some(base)
}

/// The call to look up while a contact is still being typed: `None` until it
/// ends like a whole call, with a letter after the digit.
pub fn typed_call(text: &str) -> Option<String> {
    let call = lookup_call(text)?;
    let whole = call.ends_with(|c: char| c.is_ascii_alphabetic())
        && call[1..].contains(|c: char| c.is_ascii_digit());
    whole.then_some(call)
}

fn place(call: &str) -> Place {
    let upper = call.trim().to_uppercase();
    let parts: Vec<&str> = upper.split('/').collect();
    match parts[..] {
        [_] | [_, "QRP"] => Place::Home,
        [_, "P" | "M" | "A"] => Place::SameCountry,
        _ => Place::Unknown,
    }
}

/// True if a start time (Unix seconds) is recent enough to look up unasked.
pub fn is_recent(start_utc: &str) -> bool {
    let now = crate::store::now_ms() / 1000;
    start_utc
        .parse::<i64>()
        .is_ok_and(|s| s >= now - AUTO_DAYS * 86_400)
}

/// The values a lookup offers a QSO, given what was logged. Blank-filling
/// itself is the store's job; this decides what would be true.
pub fn values_for(logged: &BTreeMap<String, String>, s: &Station) -> Vec<(&'static str, String)> {
    let get = |k: &str| logged.get(k).map(|v| v.trim()).filter(|v| !v.is_empty());
    let place = place(get("call").unwrap_or(""));

    // A park or summit, or a logged place that isn't the home one, means the
    // station was away.
    let at_a_site = ["park", "SIG", "SIG_INFO", "SOTA_REF", "WWFF_REF"]
        .iter()
        .any(|k| get(k).is_some());
    let differs = |k: &str, home: &Option<String>, len: usize| match (get(k), home) {
        (Some(a), Some(b)) => {
            let n = len.min(a.len()).min(b.len());
            !a.as_bytes()[..n].eq_ignore_ascii_case(&b.as_bytes()[..n])
        }
        _ => false,
    };
    let home = place == Place::Home
        && !at_a_site
        && !differs("grid", &s.grid, 4)
        && !differs("state", &s.state, usize::MAX)
        && !differs("county", &s.county, usize::MAX);

    let mut out = Vec::new();
    let mut add = |k: &'static str, v: &Option<String>| {
        if let Some(v) = v {
            out.push((k, v.clone()));
        }
    };
    add("name", &s.name);
    if place != Place::Unknown {
        add("country", &s.country);
    }
    if home {
        add("grid", &s.grid);
        add("state", &s.state);
        add("county", &s.county);
        add("cq_zone", &s.cq_zone);
        add("itu_zone", &s.itu_zone);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn station() -> Station {
        Station {
            name: Some("Pat Example".into()),
            country: Some("United States".into()),
            grid: Some("EN80ab".into()),
            state: Some("OH".into()),
            county: Some("OH,Franklin".into()),
            cq_zone: Some("4".into()),
            itu_zone: Some("8".into()),
        }
    }

    fn keys(logged: &[(&str, &str)]) -> Vec<&'static str> {
        let m = logged
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        values_for(&m, &station())
            .into_iter()
            .map(|(k, _)| k)
            .collect()
    }

    #[test]
    fn calls_to_look_up() {
        assert_eq!(lookup_call("w1aw").as_deref(), Some("W1AW"));
        assert_eq!(lookup_call("DL/K9ZZZ/P").as_deref(), Some("K9ZZZ"));
        assert_eq!(lookup_call("W1AW/4").as_deref(), Some("W1AW"));
        assert_eq!(lookup_call("W1AW/VP2E"), None, "either part could be it");
        assert_eq!(lookup_call("CQ"), None);
        assert_eq!(lookup_call("TEST"), None);
        assert_eq!(lookup_call("K9ZZZ?s=1"), None);
        assert_eq!(lookup_call(""), None);
    }

    #[test]
    fn half_typed_calls_wait() {
        for t in ["", "W", "WQ", "WQ5", "DL/", "4X4"] {
            assert_eq!(typed_call(t), None, "{t}");
        }
        assert_eq!(typed_call("wq5q").as_deref(), Some("WQ5Q"));
        assert_eq!(typed_call("4X4AB").as_deref(), Some("4X4AB"));
        assert_eq!(typed_call("W1AW/P").as_deref(), Some("W1AW"));
    }

    #[test]
    fn at_home_everything_is_offered() {
        assert_eq!(keys(&[("call", "K9ZZZ")]).len(), 7);
        assert_eq!(keys(&[("call", "K9ZZZ/QRP")]).len(), 7);
        assert_eq!(keys(&[("call", "K9ZZZ"), ("grid", "en80")]).len(), 7);
        assert_eq!(keys(&[("call", "K9ZZZ"), ("state", "oh")]).len(), 7);
    }

    #[test]
    fn away_from_home_the_place_is_left_blank() {
        let away = ["name", "country"];
        assert_eq!(keys(&[("call", "K9ZZZ/P")]), away);
        assert_eq!(keys(&[("call", "k9zzz/m")]), away);
        assert_eq!(keys(&[("call", "K9ZZZ"), ("park", "US-0001")]), away);
        assert_eq!(keys(&[("call", "K9ZZZ"), ("SIG_INFO", "US-0001")]), away);
        assert_eq!(keys(&[("call", "K9ZZZ"), ("SOTA_REF", "W8O/SE-001")]), away);
        assert_eq!(keys(&[("call", "K9ZZZ"), ("grid", "EM12")]), away);
        assert_eq!(keys(&[("call", "K9ZZZ"), ("state", "TX")]), away);
    }

    #[test]
    fn another_country_is_not_guessed() {
        for c in ["DL/K9ZZZ", "K9ZZZ/4", "K9ZZZ/MM", "DL/K9ZZZ/P"] {
            assert_eq!(keys(&[("call", c)]), ["name"], "{c}");
        }
    }

    #[test]
    fn odd_text_in_a_logged_grid_is_no_problem() {
        assert_eq!(keys(&[("call", "K9ZZZ"), ("grid", "é8")]).len(), 2);
    }
}
