//! M2: the log database, change records and field-source rules.

use logbook_core::store::{schema, Change, Log, Source, StoreError};

async fn log_with_qso() -> (Log, String) {
    let log = Log::open_in_memory().await.unwrap();
    let session = log.new_session(None, Some("Test")).await.unwrap();
    let id = "qso-1".to_string();
    log.create_qso(
        &id,
        &session,
        &[
            ("station_call", "WW8L"),
            ("call", "K9ZZZ"),
            ("start_utc", "1767225600"),
            ("band", "20m"),
            ("mode", "CW"),
            ("name", "Bob"),
        ],
        Source::Import,
    )
    .await
    .unwrap();
    (log, id)
}

// --- A lookup value never replaces a logged one -----------------------------

#[tokio::test]
async fn lookup_fills_blanks_only() {
    let (log, id) = log_with_qso().await;
    let filled = log
        .fill_from_lookup(
            &id,
            &[("name", "Robert"), ("grid", "EN52"), ("state", "IL")],
        )
        .await
        .unwrap();
    assert_eq!(filled, ["grid", "state"]);

    let q = log.get_qso(&id).await.unwrap().unwrap();
    assert_eq!(q.get("name"), Some("Bob"), "imported name kept");
    assert_eq!(q.get("grid"), Some("EN52"));
    assert_eq!(
        log.field_source(&id, "name").await.unwrap().unwrap().source,
        Source::Import
    );
    assert_eq!(
        log.field_source(&id, "grid").await.unwrap().unwrap().source,
        Source::Lookup
    );
}

#[tokio::test]
async fn operator_value_beats_lookup_and_lookup_cannot_take_it_back() {
    let (log, id) = log_with_qso().await;
    log.fill_from_lookup(&id, &[("grid", "EN52")])
        .await
        .unwrap();
    log.set_field(&id, "grid", Some("EN61")).await.unwrap();
    let again = log
        .fill_from_lookup(&id, &[("grid", "EN52")])
        .await
        .unwrap();
    assert!(again.is_empty());
    let q = log.get_qso(&id).await.unwrap().unwrap();
    assert_eq!(q.get("grid"), Some("EN61"));
}

#[tokio::test]
async fn a_field_the_operator_cleared_stays_clear() {
    let (log, id) = log_with_qso().await;
    log.fill_from_lookup(&id, &[("grid", "EN52")])
        .await
        .unwrap();
    log.set_field(&id, "grid", None).await.unwrap();
    let again = log
        .fill_from_lookup(&id, &[("grid", "EN52")])
        .await
        .unwrap();
    assert!(again.is_empty());
    let q = log.get_qso(&id).await.unwrap().unwrap();
    assert_eq!(q.get("grid"), None);
    // The operator can still type a value.
    log.set_field(&id, "grid", Some("EN61")).await.unwrap();
    let q = log.get_qso(&id).await.unwrap().unwrap();
    assert_eq!(q.get("grid"), Some("EN61"));
}

#[tokio::test]
async fn a_synced_lookup_with_a_higher_counter_still_loses() {
    let (log, id) = log_with_qso().await;
    let won = log
        .apply(&Change {
            device_id: "zzzz-other-device".into(),
            counter: 1_000_000,
            qso_id: id.clone(),
            field: "name".into(),
            value: Some("Robert".into()),
            source: Source::Lookup,
            time_ms: 0,
        })
        .await
        .unwrap();
    assert!(!won);
    let q = log.get_qso(&id).await.unwrap().unwrap();
    assert_eq!(q.get("name"), Some("Bob"));
    // ...but it is kept in the history.
    let h = log.history(&id).await.unwrap();
    assert!(h.iter().any(|c| c.value.as_deref() == Some("Robert")));
}

#[tokio::test]
async fn an_imported_duplicate_fills_blanks_and_replaces_lookups_only() {
    let (log, id) = log_with_qso().await;
    log.fill_from_lookup(&id, &[("grid", "EN52")])
        .await
        .unwrap();
    let filled = log
        .fill_from_import(
            &id,
            &[("name", "Robert"), ("grid", "EN51"), ("rst_sent", "599")],
        )
        .await
        .unwrap();
    assert_eq!(filled, ["grid", "rst_sent"]);
    let q = log.get_qso(&id).await.unwrap().unwrap();
    assert_eq!(q.get("name"), Some("Bob"));
    assert_eq!(q.get("grid"), Some("EN51"));
}

// --- A deleted QSO can be restored --------------------------------------------

#[tokio::test]
async fn deleted_qso_can_be_restored() {
    let (log, id) = log_with_qso().await;
    let before = log.get_qso(&id).await.unwrap().unwrap();

    log.delete_qso(&id).await.unwrap();
    assert!(log.qso_ids(false).await.unwrap().is_empty());
    assert_eq!(log.qso_ids(true).await.unwrap(), std::slice::from_ref(&id));
    let gone = log.get_qso(&id).await.unwrap().unwrap();
    assert!(gone.deleted);
    assert_eq!(gone.fields, before.fields, "deleting keeps every value");

    log.restore_qso(&id).await.unwrap();
    assert_eq!(log.qso_ids(false).await.unwrap(), std::slice::from_ref(&id));
    let back = log.get_qso(&id).await.unwrap().unwrap();
    assert_eq!(back, before);

    let deletes: Vec<_> = log
        .history(&id)
        .await
        .unwrap()
        .into_iter()
        .filter(|c| c.field == "deleted")
        .map(|c| c.value.unwrap())
        .collect();
    assert_eq!(deletes, ["1", "0"]);
}

// --- Unknown fields are kept ----------------------------------------------------

#[tokio::test]
async fn unknown_fields_are_kept_across_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log.sqlite");
    {
        let log = Log::open(&path).await.unwrap();
        let s = log.new_session(None, None).await.unwrap();
        log.create_qso(
            "q",
            &s,
            &[
                ("call", "K9ZZZ"),
                ("APP_RUMLOG_FLAGS", "x;y"),
                ("SWEATER_SIZE", "M"),
                ("MY_SIG_INFO", "US-0001"),
            ],
            Source::Import,
        )
        .await
        .unwrap();
        log.close().await;
    }
    let log = Log::open(&path).await.unwrap();
    let q = log.get_qso("q").await.unwrap().unwrap();
    assert_eq!(q.get("APP_RUMLOG_FLAGS"), Some("x;y"));
    assert_eq!(q.get("SWEATER_SIZE"), Some("M"));
    assert_eq!(q.get("MY_SIG_INFO"), Some("US-0001"));
    assert_eq!(log.migration.backup, None, "no migration was due");
}

#[tokio::test]
async fn origin_is_kept_byte_for_byte_and_never_edited() {
    let (log, id) = log_with_qso().await;
    let raw = b"<CALL:5>K9ZZZ <NAME:4>Jos\xe9 <EOR>".to_vec();
    log.add_origin(&id, None, Some("x.adi"), &raw, "windows-1252")
        .await
        .unwrap();
    assert_eq!(log.origins(&id).await.unwrap(), [raw]);

    // The database itself refuses edits and deletes. Use a file so a second
    // connection can try.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log.sqlite");
    let flog = Log::open(&path).await.unwrap();
    flog.add_origin("q", None, None, b"<EOR>", "utf-8")
        .await
        .unwrap();
    flog.close().await;
    use sqlx::Connection;
    let mut c = sqlx::SqliteConnection::connect(&format!("sqlite://{}", path.display()))
        .await
        .unwrap();
    let upd = sqlx::query("UPDATE qso_origin SET raw = x'00'")
        .execute(&mut c)
        .await;
    let del = sqlx::query("DELETE FROM qso_origin").execute(&mut c).await;
    assert!(upd.unwrap_err().to_string().contains("write-once"));
    assert!(del.unwrap_err().to_string().contains("write-once"));
}

// --- Change records -------------------------------------------------------------

#[tokio::test]
async fn every_edit_is_a_change_with_device_and_counter() {
    let (log, id) = log_with_qso().await;
    log.set_field(&id, "name", Some("Robert")).await.unwrap();
    log.set_field(&id, "name", Some("Rob")).await.unwrap();

    let h = log.history(&id).await.unwrap();
    assert!(h.iter().all(|c| c.device_id == log.device_id()));
    let counters: Vec<_> = h.iter().map(|c| c.counter).collect();
    let mut sorted = counters.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(counters, sorted, "counters strictly increase");

    let names: Vec<_> = h
        .iter()
        .filter(|c| c.field == "name")
        .map(|c| (c.source, c.value.clone().unwrap()))
        .collect();
    assert_eq!(
        names,
        [
            (Source::Import, "Bob".into()),
            (Source::Operator, "Robert".into()),
            (Source::Operator, "Rob".into()),
        ]
    );
    let q = log.get_qso(&id).await.unwrap().unwrap();
    assert_eq!(q.get("name"), Some("Rob"));
}

#[tokio::test]
async fn applying_a_change_twice_does_nothing_the_second_time() {
    let (log, id) = log_with_qso().await;
    let c = Change {
        device_id: "other".into(),
        counter: 500,
        qso_id: id.clone(),
        field: "comment".into(),
        value: Some("hello".into()),
        source: Source::Operator,
        time_ms: 0,
    };
    assert!(log.apply(&c).await.unwrap());
    assert!(!log.apply(&c).await.unwrap());
    // The local counter moved past what it saw.
    log.set_field(&id, "comment", Some("mine")).await.unwrap();
    let last = log.history(&id).await.unwrap().pop().unwrap();
    assert!(last.counter > 500);
    assert_eq!(
        log.get_qso(&id).await.unwrap().unwrap().get("comment"),
        Some("mine")
    );
}

#[tokio::test]
async fn bad_fields_and_values_are_refused() {
    let (log, id) = log_with_qso().await;
    for (f, v) in [
        ("CALL", "K1ABC"),
        ("TIME_ON", "1200"),
        ("nonsense", "x"),
        ("freq_hz", "14.074"),
        ("deleted", "yes"),
    ] {
        let e = log.set_field(&id, f, Some(v)).await.unwrap_err();
        assert!(matches!(e, StoreError::Invalid(_)), "{f}: {e}");
    }
    let e = log
        .set_field("no-such-qso", "name", Some("x"))
        .await
        .unwrap_err();
    assert!(matches!(e, StoreError::NotFound(_)));
}

// --- Merging is order-independent (rule 6) --------------------------------------

#[tokio::test]
async fn same_changes_in_any_order_give_the_same_log() {
    // Changes from three devices, including lookups, clears and deletes.
    let mut rng = 0x1234_5678_u64;
    let mut next = move || {
        rng = rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        rng >> 33
    };
    let devices = ["dev-a", "dev-b", "dev-c"];
    let fields = ["name", "grid", "comment", "deleted", "APP_X"];
    let mut changes = Vec::new();
    for i in 0..300 {
        let field = fields[(next() % 5) as usize];
        let value = match (field, next() % 4) {
            (_, 0) if field != "deleted" => None,
            ("deleted", n) => Some((n % 2).to_string()),
            (_, n) => Some(format!("v{n}")),
        };
        changes.push(Change {
            device_id: devices[(next() % 3) as usize].into(),
            counter: (i / 3) as i64 + 1 + (next() % 3) as i64,
            qso_id: format!("q{}", next() % 4),
            field: field.into(),
            value,
            source: [Source::Operator, Source::Import, Source::Lookup][(next() % 3) as usize],
            time_ms: 0,
        });
    }
    // Device + counter must be unique, as on real devices.
    changes.sort_by(|a, b| (&a.device_id, a.counter).cmp(&(&b.device_id, b.counter)));
    changes.dedup_by(|a, b| a.device_id == b.device_id && a.counter == b.counter);

    let mut results = Vec::new();
    for round in 0..4 {
        let mut order = changes.clone();
        // Shuffle, and repeat some changes.
        for i in (1..order.len()).rev() {
            order.swap(i, (next() % (i as u64 + 1)) as usize);
        }
        let repeats: Vec<_> = order.iter().take(round * 20).cloned().collect();
        order.extend(repeats);

        let log = Log::open_in_memory().await.unwrap();
        for c in &order {
            log.apply(c).await.unwrap();
        }
        let mut state = Vec::new();
        for id in log.qso_ids(true).await.unwrap() {
            let q = log.get_qso(&id).await.unwrap().unwrap();
            let mut srcs = Vec::new();
            for f in fields {
                srcs.push(log.field_source(&id, f).await.unwrap());
            }
            state.push((q, srcs));
        }
        results.push(state);
    }
    for r in &results[1..] {
        assert_eq!(r, &results[0]);
    }
}

// --- Migrations -------------------------------------------------------------------

#[tokio::test]
async fn database_is_copied_before_a_migration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log.sqlite");

    let log = Log::open(&path).await.unwrap();
    assert_eq!(log.migration.from, 0);
    assert_eq!(log.migration.to, schema::latest_version());
    assert_eq!(log.migration.backup, None, "a new log needs no copy");
    let s = log.new_session(None, None).await.unwrap();
    log.create_qso("q", &s, &[("call", "K9ZZZ")], Source::Operator)
        .await
        .unwrap();
    log.close().await;

    // A future version adds a migration.
    let mut next: Vec<schema::Migration> = schema::MIGRATIONS
        .iter()
        .map(|m| schema::Migration {
            version: m.version,
            sql: m.sql,
        })
        .collect();
    let v = schema::latest_version() + 1;
    next.push(schema::Migration {
        version: v,
        sql: "ALTER TABLE qso ADD COLUMN test_col TEXT;",
    });
    let log = Log::open_with_migrations(&path, &next).await.unwrap();
    assert_eq!(log.migration.to, v);
    let backup = log.migration.backup.clone().expect("copied first");
    assert!(backup.exists());
    assert!(log.get_qso("q").await.unwrap().is_some());
    log.close().await;

    // The copy is the old version with the data in it.
    let old = Log::open_with_migrations(&backup, schema::MIGRATIONS)
        .await
        .unwrap();
    assert_eq!(old.migration.from, schema::latest_version());
    assert!(old.get_qso("q").await.unwrap().is_some());
}
