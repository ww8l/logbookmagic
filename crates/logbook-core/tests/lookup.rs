//! Call lookups, against a stand-in for QRZ on this computer.

use logbook_core::import::{self, ImportOptions};
use logbook_core::logging::Entry;
use logbook_core::lookup::qrz::Credentials;
use logbook_core::lookup::{LookupError, Worker};
use logbook_core::store::{Log, Source};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// A stand-in QRZ. `answer` gets each request's form text.
struct FakeQrz {
    url: String,
    seen: Arc<Mutex<Vec<String>>>,
}

impl FakeQrz {
    async fn start(answer: impl Fn(&str) -> String + Send + Sync + 'static) -> FakeQrz {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/xml/current/", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = listener.accept().await.unwrap();
                let mut buf = Vec::new();
                let body = loop {
                    let mut b = [0; 4096];
                    let n = s.read(&mut b).await.unwrap();
                    buf.extend_from_slice(&b[..n]);
                    let t = String::from_utf8_lossy(&buf).into_owned();
                    if let Some((head, body)) = t.split_once("\r\n\r\n") {
                        assert!(head.starts_with("POST /xml/current/ "), "{head}");
                        let len: usize = head
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length: ")
                                    .map(|v| v.parse().unwrap())
                            })
                            .unwrap();
                        if body.len() >= len {
                            break body.to_string();
                        }
                    }
                    assert!(n > 0, "request cut short");
                };
                log.lock().unwrap().push(body.clone());
                let text = answer(&body);
                let _ = s
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                            text.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        FakeQrz { url, seen }
    }

    /// One that knows K9ZZZ and W1AW.
    async fn usual() -> FakeQrz {
        Self::start(|r| {
            if r.contains("callsign=K9ZZZ") {
                station("Pat", "OH", "Franklin", "EN80ab")
            } else if r.contains("callsign=W1AW") {
                station("Hiram", "CT", "Hartford", "FN31pr")
            } else if r.contains("callsign=") {
                session("<Error>Not found: X</Error><Key>k1</Key>")
            } else {
                session("<Key>k1</Key>")
            }
        })
        .await
    }

    fn count(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

fn session(inner: &str) -> String {
    format!("<?xml version=\"1.0\"?><QRZDatabase><Session>{inner}<SubExp>Fri Jan 1 00:00:00 2027</SubExp></Session></QRZDatabase>")
}

fn station(name: &str, state: &str, county: &str, grid: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?><QRZDatabase><Callsign><fname>{name}</fname><name>Example</name>
         <dxcc>291</dxcc><ccode>291</ccode><land>United States</land><state>{state}</state>
         <county>{county}</county><grid>{grid}</grid><geoloc>user</geoloc><cqzone>4</cqzone>
         <ituzone>8</ituzone></Callsign><Session><Key>k1</Key>
         <SubExp>Fri Jan 1 00:00:00 2027</SubExp></Session></QRZDatabase>"
    )
}

fn creds() -> Credentials {
    Credentials {
        username: "K9ZZZ".into(),
        password: "made-up&password".into(),
    }
}

fn worker(q: &FakeQrz) -> Worker {
    let mut w = Worker::new(&q.url);
    w.resume(creds());
    w
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

async fn typed(log: &Log, call: &str, f: impl Fn(&mut Entry)) -> String {
    let mut e = Entry {
        station_call: "WW8L".into(),
        call: call.into(),
        start_utc: now(),
        band: Some("20m".into()),
        mode: "CW".into(),
        session_id: log.new_session(None, None).await.unwrap(),
        ..Default::default()
    };
    f(&mut e);
    log.log_entry(&e).await.unwrap()
}

/// Steps until nothing is due.
async fn drain(w: &mut Worker, log: &Log) {
    for _ in 0..50 {
        if log.next_lookup().await.unwrap().is_none() {
            return;
        }
        let s = w.step(log).await.unwrap();
        assert_eq!(s.error, None);
    }
    panic!("the queue never emptied");
}

async fn value(log: &Log, id: &str, key: &str) -> Option<String> {
    let q = log.get_qso(id).await.unwrap().unwrap();
    q.get(key).map(str::to_string)
}

fn record(call: &str, start: i64) -> String {
    let t = import::convert::format_start(start);
    format!(
        "<CALL:{}>{call}<QSO_DATE:8>{}<TIME_ON:6>{}<BAND:3>40m<MODE:2>CW<EOR>\n",
        call.len(),
        &t[..8],
        &t[9..15]
    )
}

async fn import_text(log: &Log, text: &str) {
    let o = ImportOptions {
        station_call: Some("WW8L".into()),
        ..Default::default()
    };
    import::import(log, text.as_bytes(), &o).await.unwrap();
}

#[tokio::test]
async fn a_typed_contact_has_only_its_blanks_filled() {
    let (q, log) = (FakeQrz::usual().await, Log::open_in_memory().await.unwrap());
    let id = typed(&log, "K9ZZZ", |e| e.name = Some("Patty".into())).await;
    drain(&mut worker(&q), &log).await;
    assert_eq!(value(&log, &id, "name").await.as_deref(), Some("Patty"));
    assert_eq!(value(&log, &id, "grid").await.as_deref(), Some("EN80ab"));
    assert_eq!(
        value(&log, &id, "county").await.as_deref(),
        Some("OH,Franklin")
    );
    assert_eq!(
        log.field_source(&id, "grid").await.unwrap().unwrap().source,
        Source::Lookup
    );
    assert_eq!(log.lookups_waiting().await.unwrap(), 0);
}

#[tokio::test]
async fn one_sign_in_and_one_request_serve_a_station_worked_twice() {
    let (q, log) = (FakeQrz::usual().await, Log::open_in_memory().await.unwrap());
    typed(&log, "K9ZZZ", |_| ()).await;
    let b = typed(&log, "K9ZZZ/P", |_| ()).await;
    drain(&mut worker(&q), &log).await;
    let seen = q.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(seen[0].contains("password=made-up%26password"));
    assert!(!seen[1].contains("password"));
    assert_eq!(value(&log, &b, "grid").await, None, "portable: not at home");
    assert_eq!(
        value(&log, &b, "country").await.as_deref(),
        Some("United States")
    );
}

#[tokio::test]
async fn a_field_the_operator_cleared_stays_clear() {
    let (q, log) = (FakeQrz::usual().await, Log::open_in_memory().await.unwrap());
    let id = typed(&log, "K9ZZZ", |e| e.name = Some("Pat".into())).await;
    log.set_field(&id, "name", None).await.unwrap();
    drain(&mut worker(&q), &log).await;
    assert_eq!(value(&log, &id, "name").await, None);
    assert_eq!(value(&log, &id, "state").await.as_deref(), Some("OH"));
}

#[tokio::test]
async fn correcting_the_call_replaces_the_wrong_stations_details() {
    let (q, log) = (FakeQrz::usual().await, Log::open_in_memory().await.unwrap());
    let mut w = worker(&q);
    let id = typed(&log, "K9ZZZ", |e| e.comment = Some("hi".into())).await;
    drain(&mut w, &log).await;
    log.set_field(&id, "call", Some("W1AW")).await.unwrap();
    assert_eq!(value(&log, &id, "name").await, None, "withdrawn at once");
    drain(&mut w, &log).await;
    assert_eq!(
        value(&log, &id, "name").await.as_deref(),
        Some("Hiram Example")
    );
    assert_eq!(value(&log, &id, "state").await.as_deref(), Some("CT"));
    assert_eq!(value(&log, &id, "comment").await.as_deref(), Some("hi"));
}

#[tokio::test]
async fn adding_a_park_withdraws_the_home_address_and_removing_it_brings_it_back() {
    let (q, log) = (FakeQrz::usual().await, Log::open_in_memory().await.unwrap());
    let mut w = worker(&q);
    let id = typed(&log, "K9ZZZ", |_| ()).await;
    drain(&mut w, &log).await;
    log.set_field(&id, "park", Some("US-0001")).await.unwrap();
    drain(&mut w, &log).await;
    for k in ["grid", "state", "county", "cq_zone", "itu_zone"] {
        assert_eq!(value(&log, &id, k).await, None, "{k}");
    }
    assert_eq!(
        value(&log, &id, "name").await.as_deref(),
        Some("Pat Example")
    );
    log.set_field(&id, "park", None).await.unwrap();
    drain(&mut w, &log).await;
    assert_eq!(value(&log, &id, "state").await.as_deref(), Some("OH"));
    assert_eq!(q.count(), 2, "the saved result was reused");
}

#[tokio::test]
async fn merging_never_carries_a_home_address_to_a_contact_from_a_park() {
    let (q, log) = (FakeQrz::usual().await, Log::open_in_memory().await.unwrap());
    let mut w = worker(&q);
    let a = typed(&log, "K9ZZZ", |_| ()).await;
    drain(&mut w, &log).await;
    let b = typed(&log, "K9ZZZ", |e| e.start_utc -= 60).await;
    log.set_field(&b, "park", Some("US-0001")).await.unwrap();
    let id = log.merge(&a, &b).await.unwrap();
    drain(&mut w, &log).await;
    assert_eq!(value(&log, &id, "park").await.as_deref(), Some("US-0001"));
    assert_eq!(value(&log, &id, "state").await, None);
    assert_eq!(value(&log, &id, "grid").await, None);
    assert_eq!(
        value(&log, &id, "name").await.as_deref(),
        Some("Pat Example")
    );
    assert_eq!(log.lookups_waiting().await.unwrap(), 0);
}

#[tokio::test]
async fn only_recent_imports_are_queued_and_old_ones_can_be_asked_for() {
    let log = Log::open_in_memory().await.unwrap();
    let text = record("K9ZZZ", now() - 3600) + &record("W1AW", now() - 8 * 86_400);
    import_text(&log, &text).await;
    assert_eq!(log.lookups_waiting().await.unwrap(), 1);
    let next = log.next_lookup().await.unwrap().unwrap();
    assert_eq!(next.qso.get("call"), Some("K9ZZZ"));

    let ids = log.qso_ids(false).await.unwrap();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    log.queue_lookups(&ids, true).await.unwrap();
    assert_eq!(log.lookups_waiting().await.unwrap(), 2);
    let next = log.next_lookup().await.unwrap().unwrap();
    assert_eq!(
        next.qso.get("call"),
        Some("K9ZZZ"),
        "new contacts go before bulk ones"
    );
}

#[tokio::test]
async fn offline_contacts_wait_and_are_looked_up_later() {
    let log = Log::open_in_memory().await.unwrap();
    let id = typed(&log, "K9ZZZ", |_| ()).await;
    // A port with nothing listening.
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", l.local_addr().unwrap());
    drop(l);
    let mut w = Worker::new(&url);
    w.resume(creds());
    let s = w.step(&log).await.unwrap();
    assert!(matches!(s.error, Some(LookupError::Offline(_))), "{s:?}");
    assert!(s.wait.is_some());
    assert_eq!(log.lookups_waiting().await.unwrap(), 1);

    drain(&mut worker(&FakeQrz::usual().await), &log).await;
    assert_eq!(value(&log, &id, "state").await.as_deref(), Some("OH"));
}

#[tokio::test]
async fn a_wrong_password_is_tried_once_and_then_waits_for_a_new_one() {
    let q = FakeQrz::start(|_| session("<Error>Username/password incorrect</Error>")).await;
    let log = Log::open_in_memory().await.unwrap();
    typed(&log, "K9ZZZ", |_| ()).await;
    let s = worker(&q).step(&log).await.unwrap();
    assert!(matches!(s.error, Some(LookupError::Login(_))));
    assert_eq!(s.wait, None);
    assert_eq!(q.count(), 1);
    assert_eq!(log.lookups_waiting().await.unwrap(), 1);
}

#[tokio::test]
async fn a_refused_account_is_left_alone_for_a_day() {
    let q = FakeQrz::start(|_| session("<Error>Connection refused</Error>")).await;
    let log = Log::open_in_memory().await.unwrap();
    typed(&log, "K9ZZZ", |_| ()).await;
    let s = worker(&q).step(&log).await.unwrap();
    assert!(matches!(s.error, Some(LookupError::Refused(_))));
    assert_eq!(s.wait, Some(Duration::from_secs(86_400)));
}

#[tokio::test]
async fn an_ended_session_signs_in_again_but_never_loops() {
    // Every lookup says the session has ended, even straight after sign-in.
    let q = FakeQrz::start(|r| {
        if r.contains("callsign=") {
            session("<Error>Session Timeout</Error>")
        } else {
            session("<Key>k1</Key>")
        }
    })
    .await;
    let log = Log::open_in_memory().await.unwrap();
    typed(&log, "K9ZZZ", |_| ()).await;
    let mut w = worker(&q);
    w.sign_in(creds()).await.unwrap();
    let s = w.step(&log).await.unwrap();
    assert!(matches!(s.error, Some(LookupError::Service(_))));
    assert_eq!(q.count(), 4, "sign in, look up, sign in, look up");
    assert!(log.next_lookup().await.unwrap().is_none(), "put off");
    assert_eq!(log.lookups_waiting().await.unwrap(), 1, "not forgotten");
}

#[tokio::test]
async fn an_unknown_call_is_asked_about_once() {
    let (q, log) = (FakeQrz::usual().await, Log::open_in_memory().await.unwrap());
    typed(&log, "N0XYZ", |_| ()).await;
    typed(&log, "N0XYZ", |_| ()).await;
    drain(&mut worker(&q), &log).await;
    assert_eq!(q.count(), 2, "one sign-in and one lookup");
}

#[tokio::test]
async fn a_call_edited_during_the_lookup_never_gets_the_old_answer() {
    let (q, log) = (FakeQrz::usual().await, Log::open_in_memory().await.unwrap());
    let id = typed(&log, "K9ZZZ", |_| ()).await;
    drain(&mut worker(&q), &log).await;
    let old = log.cached_station("K9ZZZ").await.unwrap().unwrap().unwrap();
    log.set_field(&id, "call", Some("W1AW")).await.unwrap();
    log.apply_station(&id, "K9ZZZ", &old).await.unwrap();
    assert_eq!(value(&log, &id, "name").await, None);
    assert_eq!(log.lookups_waiting().await.unwrap(), 1);
}

#[tokio::test]
async fn nothing_is_sent_when_signed_out() {
    let (q, log) = (FakeQrz::usual().await, Log::open_in_memory().await.unwrap());
    typed(&log, "K9ZZZ", |_| ()).await;
    let mut w = worker(&q);
    w.sign_out();
    assert_eq!(w.step(&log).await.unwrap().wait, None);
    assert_eq!(q.count(), 0);
    assert_eq!(log.lookups_waiting().await.unwrap(), 1);
}

/// Background lookups and logging write at the same time on a real file.
#[tokio::test(flavor = "multi_thread")]
async fn lookups_never_make_logging_fail() {
    let dir = tempfile::tempdir().unwrap();
    let log = Arc::new(Log::open(&dir.path().join("log.sqlite")).await.unwrap());
    let q = FakeQrz::usual().await;
    let mut w = worker(&q);
    let l = log.clone();
    let background = tokio::spawn(async move {
        for _ in 0..80 {
            w.step(&l).await.unwrap();
        }
    });
    for i in 0..60 {
        let id = typed(&log, "K9ZZZ", |e| e.start_utc -= i * 600).await;
        log.set_field(&id, "comment", Some("hi")).await.unwrap();
    }
    background.await.unwrap();
}

#[tokio::test]
async fn a_lookup_while_typing_serves_the_contact_once_logged() {
    let (q, log) = (FakeQrz::usual().await, Log::open_in_memory().await.unwrap());
    let mut w = worker(&q);
    let s = w.look_up(&log, "K9ZZZ").await.unwrap().unwrap().unwrap();
    assert_eq!(s.unwrap().grid.as_deref(), Some("EN80ab"));
    let asked = q.count();
    let id = typed(&log, "K9ZZZ", |_| ()).await;
    drain(&mut w, &log).await;
    assert_eq!(value(&log, &id, "grid").await.as_deref(), Some("EN80ab"));
    assert_eq!(q.count(), asked, "the first answer is used again");
    assert_eq!(w.look_up(&log, "N0NE").await.unwrap(), Some(Ok(None)));
}

#[tokio::test]
async fn typing_does_not_repeat_a_refused_sign_in() {
    let q = FakeQrz::start(|_| session("<Error>Username/password incorrect</Error>")).await;
    let log = Log::open_in_memory().await.unwrap();
    let mut w = worker(&q);
    for call in ["K9ZZZ", "W1AW"] {
        let a = w.look_up(&log, call).await.unwrap().unwrap();
        assert!(matches!(a, Err(LookupError::Login(_))));
    }
    typed(&log, "K9ZZZ", |_| ()).await;
    let s = w.step(&log).await.unwrap();
    assert!(matches!(s.error, Some(LookupError::Login(_))));
    assert_eq!(s.wait, None);
    assert_eq!(q.count(), 1);
    w.sign_out();
    assert_eq!(w.look_up(&log, "K9ZZZ").await.unwrap(), None);
    assert_eq!(q.count(), 1, "nothing is sent when signed out");
}

#[tokio::test]
async fn the_password_is_asked_for_only_when_qrz_is_needed() {
    let (q, log) = (FakeQrz::usual().await, Log::open_in_memory().await.unwrap());
    worker(&q).look_up(&log, "K9ZZZ").await.unwrap();
    let asked = q.count();

    let mut w = Worker::new(&q.url);
    w.resume_locked();
    assert_eq!(w.step(&log).await.unwrap().error, None, "nothing to do");
    assert!(matches!(
        w.look_up(&log, "K9ZZZ").await.unwrap(),
        Some(Ok(Some(_)))
    ));
    let known = typed(&log, "K9ZZZ", |_| ()).await;
    drain(&mut w, &log).await;
    assert_eq!(value(&log, &known, "grid").await.as_deref(), Some("EN80ab"));
    assert_eq!(q.count(), asked, "the cache was enough");

    let new = typed(&log, "W1AW", |_| ()).await;
    let s = w.step(&log).await.unwrap();
    assert_eq!(s.error, Some(LookupError::Locked));
    assert_eq!(log.lookups_waiting().await.unwrap(), 1, "still queued");
    w.resume(creds());
    drain(&mut w, &log).await;
    assert_eq!(value(&log, &new, "grid").await.as_deref(), Some("FN31pr"));
}
