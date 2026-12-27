//! QRZ's XML lookup service, from its specification version 1.33.
//!
//! Everything goes by HTTPS POST, so neither the password nor the session key
//! is ever part of a web address.

use super::{LookupError, Station};
use std::time::Duration;

pub const URL: &str = "https://xmldata.qrz.com/xml/current/";

/// A QRZ sign-in.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Credentials({})", self.username)
    }
}

/// What QRZ last said about the account.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Account {
    /// When the subscription ends, as QRZ writes it; `None` without one.
    pub subscribed_until: Option<String>,
    /// Lookups in the last 24 hours, by QRZ's count.
    pub lookups_today: Option<String>,
    /// A notice QRZ wants shown to the user.
    pub message: Option<String>,
}

/// A parsed answer.
#[derive(Debug, Default)]
struct Answer {
    key: Option<String>,
    error: Option<String>,
    account: Account,
    station: Option<Station>,
}

pub struct Client {
    http: reqwest::Client,
    url: String,
    agent: String,
    key: Option<String>,
    pub account: Account,
}

impl Client {
    /// `url` is [`URL`], or a stand-in for tests.
    pub fn new(url: &str) -> Client {
        let agent = format!("LogbookMagic-{}", crate::version());
        Client {
            http: reqwest::Client::builder()
                .user_agent(&agent)
                .timeout(Duration::from_secs(20))
                // The password must not follow a redirect somewhere else.
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("the HTTP client has no unusual settings"),
            url: url.to_string(),
            agent,
            key: None,
            account: Account::default(),
        }
    }

    /// Forgets the session and what was said about the account.
    pub fn sign_out(&mut self) {
        self.key = None;
        self.account = Account::default();
    }

    async fn post(&self, form: &[(&str, &str)]) -> Result<Answer, LookupError> {
        let offline = |e: reqwest::Error| {
            let what = if e.is_timeout() {
                "it took too long to answer"
            } else if e.is_connect() {
                "no connection"
            } else {
                "the connection failed"
            };
            LookupError::Offline(what.into())
        };
        let r = self
            .http
            .post(&self.url)
            .form(form)
            .send()
            .await
            .map_err(offline)?;
        if !r.status().is_success() {
            return Err(LookupError::Offline(format!(
                "it answered with error {}",
                r.status().as_u16()
            )));
        }
        parse(&r.text().await.map_err(offline)?)
    }

    fn remember(&mut self, a: &Answer) {
        self.key = a.key.clone();
        if a.key.is_some() {
            self.account = a.account.clone();
        }
    }

    /// Signs in and keeps the session key for later lookups.
    pub async fn login(&mut self, c: &Credentials) -> Result<(), LookupError> {
        self.key = None;
        let a = self
            .post(&[
                ("username", &c.username),
                ("password", &c.password),
                ("agent", &self.agent),
            ])
            .await?;
        self.remember(&a);
        if self.key.is_some() {
            return Ok(());
        }
        let why = a.error.unwrap_or_else(|| "no reason given".into());
        Err(if is_refusal(&why) {
            LookupError::Refused(why)
        } else {
            LookupError::Login(why)
        })
    }

    /// Looks up a call, signing in first if needed. `None` means QRZ has no
    /// such call.
    pub async fn lookup(
        &mut self,
        c: &Credentials,
        call: &str,
    ) -> Result<Option<Station>, LookupError> {
        // A session can end at any time; if this one has, sign in once more.
        let mut fresh = false;
        loop {
            if self.key.is_none() {
                self.login(c).await?;
                fresh = true;
            }
            let key = self.key.clone().unwrap_or_default();
            let a = self
                .post(&[("s", &key), ("callsign", call), ("agent", &self.agent)])
                .await?;
            self.remember(&a);
            if let Some(s) = a.station {
                return Ok(Some(s));
            }
            match a.error {
                Some(e) if e.to_lowercase().starts_with("not found") => return Ok(None),
                Some(e) if is_refusal(&e) => return Err(LookupError::Refused(e)),
                _ if a.key.is_none() && !fresh => continue,
                Some(e) => return Err(LookupError::Service(e)),
                None => return Err(LookupError::Service("an empty answer".into())),
            }
        }
    }
}

fn is_refusal(e: &str) -> bool {
    e.to_lowercase().starts_with("connection refused")
}

fn parse(xml: &str) -> Result<Answer, LookupError> {
    // Not QRZ's XML: most likely a Wi-Fi sign-in page or an outage notice.
    let odd = || LookupError::Offline("the answer wasn't from the lookup service".into());
    let doc = roxmltree::Document::parse(xml.trim_start()).map_err(|_| odd())?;
    let root = doc.root_element();
    if root.tag_name().name() != "QRZDatabase" {
        return Err(odd());
    }
    let node = |name: &str| root.children().find(|n| n.tag_name().name() == name);
    let text = |parent: Option<roxmltree::Node>, name: &str| -> Option<String> {
        let words = parent?
            .children()
            .find(|n| n.tag_name().name() == name)?
            .text()?
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        (!words.is_empty()).then_some(words)
    };

    let s = node("Session");
    let c = node("Callsign");
    Ok(Answer {
        key: text(s, "Key"),
        error: text(s, "Error"),
        account: Account {
            subscribed_until: text(s, "SubExp")
                .filter(|v| !v.eq_ignore_ascii_case("non-subscriber")),
            lookups_today: text(s, "Count"),
            message: text(s, "Message"),
        },
        station: c.map(|_| station(|name| text(c, name))),
    })
}

/// DXCC entities whose `STATE` and `CNTY` QRZ supplies: Alaska, Hawaii and the
/// United States.
const US: [&str; 3] = ["6", "110", "291"];

fn station(get: impl Fn(&str) -> Option<String>) -> Station {
    let name = [get("fname"), get("name")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let dxcc = get("dxcc");
    // The address can be in another country than the call, such as a mailing
    // address or a QSL manager. Then it says nothing about the station.
    // The two codes can differ for one country (the United States is 291 as
    // `dxcc` but 271 as `ccode`), so the names count too.
    let address_abroad = matches!((&dxcc, get("ccode")), (Some(d), Some(c)) if *d != c)
        && get("land") != get("country");
    let mut s = Station {
        name: (!name.is_empty()).then_some(name),
        country: get("land"),
        ..Default::default()
    };
    if address_abroad {
        return s;
    }

    // `geoloc` says how good the grid is. From a ZIP code only the first four
    // characters are safe; from a state or country it is just its middle.
    let keep = match get("geoloc").as_deref() {
        Some("user" | "grid" | "geocode") => 6,
        Some("zip") => 4,
        _ => 0,
    };
    s.grid = get("grid").filter(|g| g.is_ascii() && g.len() >= 4 && keep > 0);
    if let Some(g) = &mut s.grid {
        g.truncate(keep);
    }
    if dxcc.is_some_and(|d| US.contains(&d.as_str())) {
        s.state = get("state").map(|v| v.to_uppercase());
        s.county = match (&s.state, get("county")) {
            (Some(st), Some(co)) => Some(format!("{st},{co}")),
            _ => None,
        };
    }
    let zone = |k: &str, max: u32| {
        get(k)
            .and_then(|z| z.parse::<u32>().ok())
            .filter(|z| (1..=max).contains(z))
            .map(|z| z.to_string())
    };
    s.cq_zone = zone("cqzone", 40);
    s.itu_zone = zone("ituzone", 90);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(callsign: &str) -> Station {
        parse(&format!(
            r#"<?xml version="1.0" ?><QRZDatabase version="1.33" xmlns="http://xmldata.qrz.com">
            <Callsign><call>K9ZZZ</call>{callsign}<later>new field</later></Callsign>
            <Session><Key>k</Key></Session></QRZDatabase>"#
        ))
        .unwrap()
        .station
        .unwrap()
    }

    #[test]
    fn a_us_station() {
        let s = answer(
            "<dxcc>291</dxcc><ccode>291</ccode><fname>Pat  Q</fname><name>Example</name>
             <state>oh</state><county>Franklin</county><country>United States</country>
             <land>United States</land><grid>EN80ab</grid><geoloc>user</geoloc>
             <cqzone>4</cqzone><ituzone>08</ituzone>",
        );
        assert_eq!(s.name.as_deref(), Some("Pat Q Example"));
        assert_eq!(s.county.as_deref(), Some("OH,Franklin"));
        assert_eq!(s.grid.as_deref(), Some("EN80ab"));
        assert_eq!(s.itu_zone.as_deref(), Some("8"));
    }

    #[test]
    fn country_is_the_calls_own_not_the_mailing_address() {
        let s = answer(
            "<dxcc>230</dxcc><ccode>291</ccode><land>Germany</land><state>OH</state>
             <country>United States</country><grid>EN80ab</grid><geoloc>user</geoloc>",
        );
        assert_eq!(s.country.as_deref(), Some("Germany"));
        assert_eq!((s.state, s.grid), (None, None));
    }

    #[test]
    fn the_same_country_under_two_codes_is_still_home() {
        let s = answer(
            "<dxcc>291</dxcc><ccode>271</ccode><land>United States</land><state>OH</state>
             <country>United States</country><grid>EN80ab</grid><geoloc>user</geoloc>
             <cqzone>4</cqzone>",
        );
        assert_eq!(s.state.as_deref(), Some("OH"));
        assert_eq!(s.grid.as_deref(), Some("EN80ab"));
        assert_eq!(s.cq_zone.as_deref(), Some("4"));
    }

    #[test]
    fn a_rough_grid_is_shortened_or_left_out() {
        let grid = |g: &str| answer(&format!("<grid>EN80ab</grid><geoloc>{g}</geoloc>")).grid;
        assert_eq!(grid("zip").as_deref(), Some("EN80"));
        for g in ["state", "dxcc", "none", ""] {
            assert_eq!(grid(g), None, "{g}");
        }
    }

    #[test]
    fn a_state_outside_the_us_and_a_zero_zone_are_left_out() {
        let s = answer("<dxcc>1</dxcc><state>ON</state><cqzone>0</cqzone>");
        assert_eq!((s.state, s.cq_zone), (None, None));
    }

    #[test]
    fn a_page_from_something_else_counts_as_offline() {
        for t in ["<html><body>Sign in</body></html>", "oops", ""] {
            assert!(matches!(parse(t), Err(LookupError::Offline(_))), "{t}");
        }
    }

    #[test]
    fn the_password_is_never_printed() {
        let c = Credentials {
            username: "K9ZZZ".into(),
            password: "hunter2".into(),
        };
        assert!(!format!("{c:?}").contains("hunter2"));
    }
}
