//! M4: logging by hand, searching and filtering, earlier contacts, editing.

use logbook_core::import::{self, ImportOptions};
use logbook_core::logging::{Entry, Filter};
use logbook_core::store::{Log, Source, UploadStatus};

async fn log_and_session() -> (Log, String) {
    let log = Log::open_in_memory().await.unwrap();
    let s = log.new_session(None, Some("Logbook Magic")).await.unwrap();
    (log, s)
}

fn entry(session: &str, call: &str, t: i64) -> Entry {
    Entry {
        station_call: "WW8L".into(),
        call: call.into(),
        start_utc: t,
        end_utc: Some(t + 60),
        band: Some("20m".into()),
        freq_hz: Some(14_025_000),
        mode: "CW".into(),
        rst_sent: Some("599".into()),
        rst_rcvd: Some("579".into()),
        session_id: session.into(),
        ..Default::default()
    }
}

const T: i64 = 1_798_160_400; // 2026-12-25 01:00:00 UTC

#[tokio::test]
async fn a_typed_contact_is_logged_by_the_operator_and_pending() {
    let (log, s) = log_and_session().await;
    let id = log.log_entry(&entry(&s, " k9zzz ", T)).await.unwrap();
    let q = log.get_qso(&id).await.unwrap().unwrap();
    assert_eq!(q.get("call"), Some("K9ZZZ"));
    assert_eq!(q.get("station_call"), Some("WW8L"));
    assert_eq!(q.get("band"), Some("20m"));
    assert_eq!(q.get("end_utc"), Some((T + 60).to_string().as_str()));
    assert_eq!(q.get("session_id"), Some(s.as_str()));
    assert_eq!(
        log.field_source(&id, "call").await.unwrap().unwrap().source,
        Source::Operator
    );
    let ups = log.uploads(&id).await.unwrap();
    assert_eq!(ups.len(), 6);
    assert!(ups.iter().all(|(_, st)| *st == UploadStatus::Pending));
}

#[tokio::test]
async fn band_comes_from_frequency_and_mode_is_normalized() {
    let (log, s) = log_and_session().await;
    let mut e = entry(&s, "K9ZZZ", T);
    e.band = None;
    e.freq_hz = Some(7_185_000);
    e.mode = "lsb".into();
    let id = log.log_entry(&e).await.unwrap();
    let q = log.get_qso(&id).await.unwrap().unwrap();
    assert_eq!(q.get("band"), Some("40m"));
    assert_eq!(q.get("mode"), Some("SSB"));
    assert_eq!(q.get("submode"), Some("LSB"));
}

#[tokio::test]
async fn mistakes_are_refused() {
    let (log, s) = log_and_session().await;
    let mut e = entry(&s, "", T);
    assert!(log.log_entry(&e).await.is_err(), "no call");
    e.call = "K9ZZZ".into();
    e.freq_hz = Some(7_025_000);
    assert!(log.log_entry(&e).await.is_err(), "frequency not in band");
    e.freq_hz = None;
    e.band = None;
    assert!(log.log_entry(&e).await.is_err(), "no band");
    assert_eq!(log.qso_count().await.unwrap(), 0);
}

#[tokio::test]
async fn two_contacts_in_one_second_are_both_logged() {
    let (log, s) = log_and_session().await;
    let a = log.log_entry(&entry(&s, "K9ZZZ", T)).await.unwrap();
    let b = log.log_entry(&entry(&s, "K9ZZZ", T)).await.unwrap();
    assert_ne!(a, b);
    assert_eq!(log.qso_count().await.unwrap(), 2);
}

#[tokio::test]
async fn search_and_filters() {
    let (log, s) = log_and_session().await;
    let mut a = entry(&s, "K9ZZZ", T);
    a.name = Some("Bob".into());
    log.log_entry(&a).await.unwrap();
    let mut b = entry(&s, "N0CALL", T + 86_400);
    b.band = Some("40m".into());
    b.freq_hz = None;
    b.mode = "FT4".into();
    log.log_entry(&b).await.unwrap();
    let mut c = entry(&s, "W9ZZZ", T + 2 * 86_400);
    c.comment = Some("50% copy".into());
    log.log_entry(&c).await.unwrap();

    let calls = |rows: Vec<logbook_core::logging::Row>| -> Vec<String> {
        rows.into_iter().map(|r| r.call.unwrap()).collect()
    };
    let all = log.query(&Filter::default()).await.unwrap();
    assert_eq!(calls(all), ["W9ZZZ", "N0CALL", "K9ZZZ"], "newest first");

    let f = |text: &str| Filter {
        text: Some(text.into()),
        ..Default::default()
    };
    assert_eq!(
        calls(log.query(&f("zzz")).await.unwrap()),
        ["W9ZZZ", "K9ZZZ"]
    );
    assert_eq!(calls(log.query(&f("bob")).await.unwrap()), ["K9ZZZ"]);
    assert_eq!(calls(log.query(&f("50%")).await.unwrap()), ["W9ZZZ"]);
    assert!(
        log.query(&f("5%x")).await.unwrap().is_empty(),
        "% is literal"
    );

    let band = Filter {
        band: Some("40M".into()),
        ..Default::default()
    };
    assert_eq!(calls(log.query(&band).await.unwrap()), ["N0CALL"]);
    let mode = Filter {
        mode: Some("FT4".into()),
        ..Default::default()
    };
    assert_eq!(calls(log.query(&mode).await.unwrap()), ["N0CALL"]);
    let mode = Filter {
        mode: Some("MFSK".into()),
        ..Default::default()
    };
    assert_eq!(calls(log.query(&mode).await.unwrap()), ["N0CALL"]);

    let dates = Filter {
        from_utc: Some(T + 86_400),
        to_utc: Some(T + 2 * 86_400),
        ..Default::default()
    };
    assert_eq!(calls(log.query(&dates).await.unwrap()), ["N0CALL"]);

    let (bands, modes) = log.bands_and_modes().await.unwrap();
    assert_eq!(bands, ["40m", "20m"]);
    assert!(modes.contains(&"FT4".to_string()) && modes.contains(&"CW".to_string()));
}

#[tokio::test]
async fn deleted_qsos_leave_the_table_and_come_back_on_undo() {
    let (log, s) = log_and_session().await;
    let id = log.log_entry(&entry(&s, "K9ZZZ", T)).await.unwrap();
    log.delete_qso(&id).await.unwrap();
    assert!(log.query(&Filter::default()).await.unwrap().is_empty());
    log.restore_qso(&id).await.unwrap();
    assert_eq!(log.query(&Filter::default()).await.unwrap().len(), 1);
}

#[tokio::test]
async fn earlier_contacts_include_portable_forms() {
    let (log, s) = log_and_session().await;
    for (i, c) in ["K9ZZZ", "K9ZZZ/P", "VE3/K9ZZZ", "K9ZZ", "AK9ZZZ"]
        .iter()
        .enumerate()
    {
        log.log_entry(&entry(&s, c, T + i as i64 * 600))
            .await
            .unwrap();
    }
    let e = log.earlier_contacts("k9zzz/m", 2).await.unwrap();
    assert_eq!(e.total, 3);
    let recent: Vec<_> = e.recent.iter().map(|r| r.call.clone().unwrap()).collect();
    assert_eq!(recent, ["VE3/K9ZZZ", "K9ZZZ/P"]);
    assert_eq!(log.earlier_contacts("K9", 10).await.unwrap().total, 0);
}

#[tokio::test]
async fn edits_keep_their_history() {
    let (log, s) = log_and_session().await;
    let id = log.log_entry(&entry(&s, "K9ZZZ", T)).await.unwrap();
    log.set_field(&id, "rst_rcvd", Some("559")).await.unwrap();
    let rst: Vec<_> = log
        .history(&id)
        .await
        .unwrap()
        .into_iter()
        .filter(|c| c.field == "rst_rcvd")
        .map(|c| c.value.unwrap())
        .collect();
    assert_eq!(rst, ["579", "559"]);
}

#[tokio::test]
async fn settings_are_kept() {
    let (log, _) = log_and_session().await;
    assert_eq!(log.setting("station_call").await.unwrap(), None);
    log.set_setting("station_call", "WW8L").await.unwrap();
    assert_eq!(
        log.setting("station_call").await.unwrap().as_deref(),
        Some("WW8L")
    );
}

#[tokio::test]
async fn a_typed_contact_matches_a_later_import_of_the_same_qso() {
    // Logged by hand, then WSJT-X's copy arrives: same QSO, no new entry.
    let (log, s) = log_and_session().await;
    let mut e = entry(&s, "K9ZZZ", T);
    e.mode = "FT8".into();
    log.log_entry(&e).await.unwrap();
    let text = "<STATION_CALLSIGN:4>WW8L <CALL:5>K9ZZZ <QSO_DATE:8>20261225 <TIME_ON:6>010015 \
                <BAND:3>20m <MODE:3>FT8 <GRIDSQUARE:4>EN52 <EOR>";
    let r = import::import(&log, text.as_bytes(), &ImportOptions::default())
        .await
        .unwrap();
    assert_eq!((r.added, r.merged), (0, 1));
    let ids = log.qso_ids(false).await.unwrap();
    assert_eq!(ids.len(), 1);
    let q = log.get_qso(&ids[0]).await.unwrap().unwrap();
    assert_eq!(q.get("grid"), Some("EN52"), "blank filled from the import");
}
