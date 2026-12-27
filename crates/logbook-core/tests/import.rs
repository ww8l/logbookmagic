//! M3: IDs, duplicate matching, the review list, upload choices, export and
//! the lossless check.

use logbook_core::adif::{self, synthetic::synthetic_log};
use logbook_core::export::{export_between, export_log};
use logbook_core::import::{self, Action, ImportOptions};
use logbook_core::lossless;
use logbook_core::store::{Log, ReviewAction, Service, UploadStatus};
use std::path::PathBuf;

fn fixture(name: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/adif")
        .join(name);
    std::fs::read(p).unwrap()
}

const FIXTURES: &[&str] = &[
    "app_and_userdef.adi",
    "band_freq.adi",
    "bom.adi",
    "cr_only.adi",
    "crlf.adi",
    "header_no_eoh.adi",
    "header_starts_with_tag.adi",
    "lengths_in_bytes.adi",
    "lengths_in_chars.adi",
    "mixed_endings.adi",
    "mode_as_submode.adi",
    "no_header.adi",
    "tag_case.adi",
    "time_on_4_and_6.adi",
    "unfinished.adi",
    "windows1252.adi",
    "wrong_length.adi",
];

fn opts(upload: bool) -> ImportOptions {
    ImportOptions {
        upload,
        station_call: Some("WW8L".into()),
        source_file: None,
        ..Default::default()
    }
}

/// One made-up record.
fn rec(call: &str, time: &str, band: &str, mode: &str, extra: &str) -> String {
    format!(
        "<STATION_CALLSIGN:4>WW8L <CALL:{}>{call} <QSO_DATE:8>20261220 <TIME_ON:{}>{time} \
         <BAND:{}>{band} <MODE:{}>{mode} {extra}<EOR>\n",
        call.len(),
        time.len(),
        band.len(),
        mode.len()
    )
}

// --- Importing twice adds nothing the second time ---------------------------------

#[tokio::test]
async fn importing_twice_adds_zero_qsos() {
    for name in FIXTURES {
        let log = Log::open_in_memory().await.unwrap();
        let bytes = fixture(name);
        let first = import::import(&log, &bytes, &opts(false)).await.unwrap();
        let count = log.qso_count().await.unwrap();
        let changes = log.all_changes().await.unwrap().len();
        let second = import::import(&log, &bytes, &opts(false)).await.unwrap();
        assert_eq!(second.added, 0, "{name}");
        assert_eq!(second.merged, 0, "{name}");
        assert_eq!(log.qso_count().await.unwrap(), count, "{name}");
        assert_eq!(
            log.all_changes().await.unwrap().len(),
            changes,
            "{name}: nothing changed the second time"
        );
        assert!(first.added > 0, "{name}");
    }
}

#[tokio::test]
async fn importing_a_big_file_twice_adds_zero() {
    let text = synthetic_log(3000);
    let log = Log::open_in_memory().await.unwrap();
    let a = import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!(a.added + a.merged + a.duplicates, 3000);
    let b = import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!((b.added, b.merged, b.duplicates), (0, 0, 3000));
}

#[tokio::test]
async fn the_same_record_gets_the_same_id_on_two_devices() {
    let text = synthetic_log(50);
    let a = Log::open_in_memory().await.unwrap();
    let b = Log::open_in_memory().await.unwrap();
    import::import(&a, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    import::import(&b, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!(
        a.qso_ids(true).await.unwrap(),
        b.qso_ids(true).await.unwrap()
    );
    assert_ne!(a.device_id(), b.device_id());
}

// --- Lossless check ------------------------------------------------------------------

#[tokio::test]
async fn lossless_check_passes_on_every_fixture() {
    for name in FIXTURES {
        let r = lossless::check(&fixture(name)).await.unwrap();
        assert!(r.passed(), "{name}:\n{}", r.to_text());
        assert!(r.qsos_after > 0, "{name}");
    }
}

#[tokio::test]
async fn lossless_check_lists_normalizations() {
    let r = lossless::check(&fixture("mode_as_submode.adi"))
        .await
        .unwrap();
    assert!(r.passed());
    let text = r.to_text();
    assert!(
        text.contains("Submode written in MODE moved to SUBMODE"),
        "{text}"
    );
    let r = lossless::check(&fixture("band_freq.adi")).await.unwrap();
    let text = r.to_text();
    assert!(
        text.contains("Missing band filled from the frequency"),
        "{text}"
    );
    assert!(text.contains("Frequency rounded"), "{text}");
}

#[tokio::test]
async fn lossless_check_reports_a_repeated_field() {
    let text = format!(
        "x<EOH>\n{}",
        rec("K9ZZZ", "1200", "20m", "CW", "<NOTES:1>a <NOTES:1>b ")
    );
    let r = lossless::check(text.as_bytes()).await.unwrap();
    assert!(!r.passed());
    assert_eq!(r.lost.len(), 1);
    assert_eq!(r.lost[0].field, "NOTES");
    assert_eq!(r.lost[0].original, "b");
}

#[tokio::test]
async fn lossless_check_on_a_large_file() {
    let text = synthetic_log(5000);
    let r = lossless::check(text.as_bytes()).await.unwrap();
    assert!(r.passed(), "{}", r.to_text());
    assert_eq!(r.qsos_after, 5000);
}

// --- Duplicate matching ---------------------------------------------------------------

async fn log_with(records: &str) -> Log {
    let log = Log::open_in_memory().await.unwrap();
    import::import(&log, format!("x<EOH>\n{records}").as_bytes(), &opts(false))
        .await
        .unwrap();
    log
}

async fn plan_for(log: &Log, records: &str) -> import::Plan {
    let text = format!("x<EOH>\n{records}");
    import::plan(log, &adif::parse(text.as_bytes()), &opts(false))
        .await
        .unwrap()
}

#[tokio::test]
async fn within_two_minutes_merges_automatically() {
    let log = log_with(&rec("K9ZZZ", "120000", "20m", "CW", "<RST_SENT:3>599 ")).await;
    let incoming = rec(
        "K9ZZZ",
        "120130",
        "20m",
        "CW",
        "<NAME:3>Bob <RST_SENT:3>579 ",
    );
    let p = plan_for(&log, &incoming).await;
    assert!(matches!(
        p.items[0].action,
        Action::Merge { seconds: 90, .. }
    ));

    let r = import::import(&log, format!("x<EOH>\n{incoming}").as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!((r.added, r.merged), (0, 1));
    assert_eq!(log.qso_count().await.unwrap(), 1);
    let ids = log.qso_ids(false).await.unwrap();
    let q = log.get_qso(&ids[0]).await.unwrap().unwrap();
    assert_eq!(q.get("name"), Some("Bob"), "blank filled");
    // Which RST wins depends on which ID is smaller; either way the other
    // value is kept in the original record.
    assert!(matches!(q.get("rst_sent"), Some("599") | Some("579")));
    // Both original records are kept and reachable from the survivor.
    assert_eq!(log.origins(&ids[0]).await.unwrap().len(), 2);

    // The smaller ID survives.
    let both = [
        p.items[0].id.clone(),
        log.resolve_id(&p.items[0].id).await.unwrap(),
    ];
    assert_eq!(ids[0], *both.iter().min().unwrap());
}

#[tokio::test]
async fn usb_lsb_and_ssb_count_as_one_mode() {
    let log = log_with(&rec("K9ZZZ", "1200", "20m", "USB", "")).await;
    let p = plan_for(&log, &rec("K9ZZZ", "1201", "20m", "SSB", "")).await;
    assert!(matches!(p.items[0].action, Action::Merge { .. }));
    let p = plan_for(&log, &rec("K9ZZZ", "1201", "20m", "CW", "")).await;
    assert_eq!(p.items[0].action, Action::New);
    let p = plan_for(&log, &rec("K9ZZZ", "1201", "40m", "USB", "")).await;
    assert_eq!(p.items[0].action, Action::New);
}

#[tokio::test]
async fn two_to_thirty_minutes_goes_to_review() {
    let log = log_with(&rec("K9ZZZ", "1200", "20m", "CW", "")).await;
    let p = plan_for(&log, &rec("K9ZZZ", "1210", "20m", "CW", "")).await;
    assert!(matches!(
        p.items[0].action,
        Action::Review { seconds: 600, .. }
    ));
    let p = plan_for(&log, &rec("K9ZZZ", "1231", "20m", "CW", "")).await;
    assert_eq!(p.items[0].action, Action::New, "over 30 minutes: separate");
}

#[tokio::test]
async fn different_parks_never_merge_automatically() {
    let log = log_with(&rec("K9ZZZ", "1200", "20m", "CW", "<POTA_REF:7>US-0001 ")).await;
    let other = |t: &str, park: &str| rec("K9ZZZ", t, "20m", "CW", &format!("<POTA_REF:7>{park} "));
    let p = plan_for(&log, &other("1201", "US-0002")).await;
    assert!(matches!(p.items[0].action, Action::Review { .. }));
    let p = plan_for(&log, &other("1201", "US-0001")).await;
    assert!(
        matches!(p.items[0].action, Action::Merge { .. }),
        "same park merges"
    );

    // At the very same second the record has the same ID: it is the same
    // QSO. The log keeps its park, and the difference is reported.
    let p = plan_for(&log, &other("1200", "US-0002")).await;
    assert!(matches!(p.items[0].action, Action::Duplicate { .. }));
    assert!(p.problems.iter().any(|(_, m)| m.contains("US-0002")));
}

#[tokio::test]
async fn close_records_in_one_file_go_to_review() {
    let log = Log::open_in_memory().await.unwrap();
    let records = rec("K9ZZZ", "1200", "20m", "CW", "") + &rec("K9ZZZ", "1201", "20m", "CW", "");
    let p = plan_for(&log, &records).await;
    assert_eq!(p.items[0].action, Action::New);
    assert!(matches!(
        p.items[1].action,
        Action::Review { seconds: 60, .. }
    ));
}

#[tokio::test]
async fn the_same_record_twice_in_one_file_is_one_qso() {
    let log = Log::open_in_memory().await.unwrap();
    let r = rec("K9ZZZ", "1200", "20m", "CW", "");
    let res = import::import(&log, format!("x<EOH>\n{r}{r}").as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!((res.added, res.duplicates), (1, 1));
    assert_eq!(log.qso_count().await.unwrap(), 1);
}

// --- Review list -----------------------------------------------------------------------

#[tokio::test]
async fn review_keeps_both_and_holds_uploads_until_resolved() {
    let log = log_with(&rec("K9ZZZ", "1200", "20m", "CW", "")).await;
    let text = format!("x<EOH>\n{}", rec("K9ZZZ", "1210", "20m", "CW", ""));
    let r = import::import(&log, text.as_bytes(), &opts(true))
        .await
        .unwrap();
    assert_eq!((r.added, r.reviews), (1, 1));
    assert_eq!(log.qso_count().await.unwrap(), 2);

    let reviews = log.open_reviews().await.unwrap();
    assert_eq!(reviews.len(), 1);
    let ups = log.uploads(&reviews[0].qso_id).await.unwrap();
    assert!(ups.iter().all(|(_, s)| *s == UploadStatus::Held));

    log.resolve_review(reviews[0].id, ReviewAction::KeepBoth)
        .await
        .unwrap();
    assert!(log.open_reviews().await.unwrap().is_empty());
    let ups = log.uploads(&reviews[0].qso_id).await.unwrap();
    assert!(
        ups.iter().all(|(_, s)| *s == UploadStatus::Pending),
        "box was checked"
    );
}

#[tokio::test]
async fn review_merge_joins_them() {
    let log = log_with(&rec("K9ZZZ", "1200", "20m", "CW", "")).await;
    let text = format!(
        "x<EOH>\n{}",
        rec("K9ZZZ", "1210", "20m", "CW", "<NAME:3>Bob ")
    );
    import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    let rv = &log.open_reviews().await.unwrap()[0];
    let survivor = log
        .resolve_review(rv.id, ReviewAction::Merge)
        .await
        .unwrap();
    assert_eq!(log.qso_count().await.unwrap(), 1);
    assert_eq!(survivor, rv.qso_id.clone().min(rv.other_id.clone()));
    let q = log.get_qso(&survivor).await.unwrap().unwrap();
    assert_eq!(q.get("name"), Some("Bob"));
    // Uploads stay held: the box was unchecked.
    let ups = log.uploads(&survivor).await.unwrap();
    assert!(ups.iter().all(|(_, s)| *s == UploadStatus::Held));
}

// --- Upload choice ---------------------------------------------------------------------

#[tokio::test]
async fn unchecked_box_holds_everything() {
    let log = Log::open_in_memory().await.unwrap();
    let text = format!("x<EOH>\n{}", rec("K9ZZZ", "1200", "20m", "CW", ""));
    import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    let id = &log.qso_ids(false).await.unwrap()[0];
    let ups = log.uploads(id).await.unwrap();
    assert_eq!(ups.len(), 6);
    assert!(ups.iter().all(|(_, s)| *s == UploadStatus::Held));

    // Editing doesn't release a hold.
    log.set_field(id, "name", Some("Bob")).await.unwrap();
    let ups = log.uploads(id).await.unwrap();
    assert!(ups.iter().all(|(_, s)| *s == UploadStatus::Held));
}

#[tokio::test]
async fn checked_box_makes_pending_except_already_sent() {
    let log = Log::open_in_memory().await.unwrap();
    let text = format!(
        "x<EOH>\n{}",
        rec(
            "K9ZZZ",
            "1200",
            "20m",
            "CW",
            "<LOTW_QSL_SENT:1>Y <QRZCOM_QSO_UPLOAD_STATUS:1>Y "
        )
    );
    let p = import::plan(&log, &adif::parse(text.as_bytes()), &opts(true))
        .await
        .unwrap();
    let would: Vec<_> = p.uploads_if_checked.iter().map(|(s, n)| (*s, *n)).collect();
    assert!(would.contains(&(Service::Lotw, 0)));
    assert!(would.contains(&(Service::ClubLog, 1)));

    import::import(&log, text.as_bytes(), &opts(true))
        .await
        .unwrap();
    let id = &log.qso_ids(false).await.unwrap()[0];
    for (s, st) in log.uploads(id).await.unwrap() {
        let want = match s {
            Service::Lotw | Service::Qrz => UploadStatus::Sent,
            _ => UploadStatus::Pending,
        };
        assert_eq!(st, want, "{s:?}");
    }
}

#[tokio::test]
async fn already_sent_is_recorded_even_when_unchecked() {
    let log = Log::open_in_memory().await.unwrap();
    let text = format!(
        "x<EOH>\n{}",
        rec("K9ZZZ", "1200", "20m", "CW", "<EQSL_QSL_SENT:1>Y ")
    );
    import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    let id = &log.qso_ids(false).await.unwrap()[0];
    for (s, st) in log.uploads(id).await.unwrap() {
        let want = if s == Service::Eqsl {
            UploadStatus::Sent
        } else {
            UploadStatus::Held
        };
        assert_eq!(st, want, "{s:?}");
    }
}

// --- Station call, preview, export ---------------------------------------------------

#[tokio::test]
async fn missing_station_call_must_be_chosen() {
    let log = Log::open_in_memory().await.unwrap();
    let text = "<CALL:5>K9ZZZ <QSO_DATE:8>20261220 <TIME_ON:4>1200 <BAND:3>20m <MODE:2>CW <EOR>";
    let none = ImportOptions::default();
    let p = import::plan(&log, &adif::parse(text.as_bytes()), &none)
        .await
        .unwrap();
    assert_eq!(p.missing_station_call, 1);
    assert!(import::import(&log, text.as_bytes(), &none).await.is_err());
    assert_eq!(log.qso_count().await.unwrap(), 0);

    import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    let id = &log.qso_ids(false).await.unwrap()[0];
    let q = log.get_qso(id).await.unwrap().unwrap();
    assert_eq!(q.get("station_call"), Some("WW8L"));
}

#[tokio::test]
async fn preview_saves_nothing() {
    let log = Log::open_in_memory().await.unwrap();
    let text = synthetic_log(100);
    let p = import::plan(&log, &adif::parse(text.as_bytes()), &opts(true))
        .await
        .unwrap();
    assert_eq!(p.new, 100);
    assert_eq!(log.qso_count().await.unwrap(), 0);
    assert!(log.all_changes().await.unwrap().is_empty());
}

#[tokio::test]
async fn export_carries_the_id_and_comes_back_as_the_same_qsos() {
    let log = Log::open_in_memory().await.unwrap();
    import::import(&log, &fixture("app_and_userdef.adi"), &opts(false))
        .await
        .unwrap();
    import::import(&log, synthetic_log(200).as_bytes(), &opts(false))
        .await
        .unwrap();
    let out = export_log(&log).await.unwrap();
    assert!(out.contains("<APP_LOGBOOKMAGIC_ID:36>6f1c2a3b-0000-5000-8000-000000000001"));
    let back = adif::parse(out.as_bytes());
    assert_eq!(back.records.len() as i64, log.qso_count().await.unwrap());
    assert!(back
        .records
        .iter()
        .all(|r| r.get("APP_LOGBOOKMAGIC_ID").is_some()));
    let r = import::import(&log, out.as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!((r.added, r.merged), (0, 0));
}

#[tokio::test]
async fn export_can_be_limited_to_a_range_of_dates() {
    let log = Log::open_in_memory().await.unwrap();
    // The first and last second of 2026-12-20, and the days either side.
    let on = |call: &str, date: &str, time: &str| {
        rec(call, time, "20m", "CW", "<APP_TEST_KEEP:1>x ").replace("20261220", date)
    };
    let text = format!(
        "x<EOH>\n{}{}{}{}{}",
        on("K1AAA", "20261219", "235959"),
        on("K2BBB", "20261220", "000000"),
        on("K3CCC", "20261220", "235959"),
        on("K4DDD", "20261221", "000000"),
        on("K5EEE", "20261220", "120000"),
    );
    import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    let gone = log
        .all_qsos()
        .await
        .unwrap()
        .into_iter()
        .find(|q| q.get("call") == Some("K5EEE"))
        .unwrap();
    log.delete_qso(&gone.id).await.unwrap();

    let day = 1_797_724_800; // 2026-12-20 00:00 UTC
    let next = day + 86_400;
    for (from, to, want) in [
        (Some(day), Some(next), vec!["K2BBB", "K3CCC"]),
        (Some(day), None, vec!["K2BBB", "K3CCC", "K4DDD"]),
        (None, Some(next), vec!["K1AAA", "K2BBB", "K3CCC"]),
        (None, None, vec!["K1AAA", "K2BBB", "K3CCC", "K4DDD"]),
        (Some(next + 1), None, vec![]),
    ] {
        let (out, n) = export_between(&log, from, to).await.unwrap();
        let back = adif::parse(out.as_bytes());
        let calls: Vec<_> = back
            .records
            .iter()
            .map(|r| r.get("CALL").unwrap())
            .collect();
        assert_eq!(calls, want);
        assert_eq!(n, want.len());
        assert_eq!(log.count_between(from, to).await.unwrap(), n as i64);
        // Extra fields come along, as in a full export.
        assert!(back
            .records
            .iter()
            .all(|r| r.get("APP_TEST_KEEP").is_some()));
    }
}

#[tokio::test]
async fn deleted_qsos_are_not_exported_and_not_revived() {
    let log = Log::open_in_memory().await.unwrap();
    let text = format!("x<EOH>\n{}", rec("K9ZZZ", "1200", "20m", "CW", ""));
    import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    let id = log.qso_ids(false).await.unwrap()[0].clone();
    log.delete_qso(&id).await.unwrap();
    assert!(!export_log(&log).await.unwrap().contains("K9ZZZ"));
    let r = import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!(r.added, 0);
    assert_eq!(log.qso_count().await.unwrap(), 0);
}

// --- The same QSO twice in one file, with different details ---------------------

#[tokio::test]
async fn a_repeat_with_different_details_is_kept_for_review() {
    let log = Log::open_in_memory().await.unwrap();
    let a = rec("K9ZZZ", "120000", "20m", "CW", "<RST_RCVD:3>599 ");
    let b = rec("K9ZZZ", "120000", "20m", "CW", "<RST_RCVD:2>1D ");
    let text = format!("x<EOH>\n{a}{b}");
    let r = import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!((r.added, r.reviews, r.duplicates), (2, 1, 0));
    let rsts: Vec<_> = {
        let mut v = Vec::new();
        for id in log.qso_ids(false).await.unwrap() {
            let q = log.get_qso(&id).await.unwrap().unwrap();
            v.push(q.get("rst_rcvd").unwrap().to_string());
        }
        v.sort();
        v
    };
    assert_eq!(rsts, ["1D", "599"], "both values kept");

    // Importing again adds nothing.
    let again = import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!((again.added, again.duplicates), (0, 2));

    // And nothing is lost.
    let check = lossless::check(text.as_bytes()).await.unwrap();
    assert!(check.passed(), "{}", check.to_text());
}

#[tokio::test]
async fn a_repeat_that_only_adds_fields_is_the_same_qso() {
    let log = Log::open_in_memory().await.unwrap();
    let a = rec("K9ZZZ", "120000", "20m", "CW", "<NAME:3>Bob ");
    let b = rec("K9ZZZ", "120000", "20m", "CW", "<NAME:3>Bob <QTH:6>Peoria ");
    let text = format!("x<EOH>\n{a}{b}{a}");
    let r = import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!((r.added, r.duplicates, r.reviews), (1, 2, 0));
    let id = &log.qso_ids(false).await.unwrap()[0];
    let q = log.get_qso(id).await.unwrap().unwrap();
    assert_eq!(q.get("QTH"), Some("Peoria"));
    assert!(lossless::check(text.as_bytes()).await.unwrap().passed());
}

#[tokio::test]
async fn three_versions_of_one_qso_are_all_kept() {
    let log = Log::open_in_memory().await.unwrap();
    let v = |rst: &str| {
        rec(
            "K9ZZZ",
            "120000",
            "20m",
            "CW",
            &format!("<RST_RCVD:{}>{rst} ", rst.len()),
        )
    };
    let text = format!("x<EOH>\n{}{}{}{}", v("599"), v("1D"), v("2F"), v("1D"));
    let r = import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!((r.added, r.duplicates), (3, 1));
    let again = import::import(&log, text.as_bytes(), &opts(false))
        .await
        .unwrap();
    assert_eq!(again.added, 0);
    let c = lossless::check(text.as_bytes()).await.unwrap();
    assert!(c.passed(), "{}", c.to_text());
}

#[tokio::test]
async fn all_reviews_can_be_kept_at_once() {
    let log = Log::open_in_memory().await.unwrap();
    let mut text = String::from("x<EOH>\n");
    for m in 0..5 {
        text += &rec("K9ZZZ", &format!("12{m}0"), "20m", "FT8", "");
    }
    let r = import::import(&log, text.as_bytes(), &opts(true))
        .await
        .unwrap();
    assert_eq!(r.reviews, 4);
    let n = log
        .resolve_all_reviews(ReviewAction::KeepBoth)
        .await
        .unwrap();
    assert_eq!(n, 4);
    assert!(log.open_reviews().await.unwrap().is_empty());
    assert_eq!(log.qso_count().await.unwrap(), 5);
    for id in log.qso_ids(false).await.unwrap() {
        let ups = log.uploads(&id).await.unwrap();
        assert!(
            ups.iter().all(|(_, s)| *s == UploadStatus::Pending),
            "box was checked"
        );
    }
}
