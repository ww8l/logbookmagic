//! Numbered schema migrations.
//!
//! The schema version is SQLite's `user_version`. Before running any migration
//! on a database that already has a schema, the database is copied beside
//! itself as `<name>.before-v<N>.sqlite`. Migrations are never edited once
//! released: add a new one instead.

use sqlx::{Connection, SqliteConnection};
use std::path::{Path, PathBuf};

/// One migration: the version it brings the database to, and its SQL.
pub struct Migration {
    pub version: i64,
    pub sql: &'static str,
}

/// Every migration, in order.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: V1,
    },
    Migration {
        version: 2,
        sql: V2,
    },
    Migration {
        version: 3,
        sql: V3,
    },
];

// Inside the database, QSOs and devices are referred to by small numbers
// (`qso.n`, `device.n`) to keep the change history compact. Their real IDs
// are `qso.id` and `device.id`; only those ever leave the database.
//
// Sources are stored as numbers: 0 = operator, 1 = import, 2 = lookup.
const V1: &str = r#"
-- Settings for this device's log: device ID and logical counter.
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

CREATE TABLE device (
    n  INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE session (
    id         TEXT PRIMARY KEY,
    device_id  TEXT NOT NULL,
    radio      TEXT,
    software   TEXT,
    started_at INTEGER NOT NULL            -- Unix seconds, UTC
) STRICT;

-- The current value of every field, worked out from the change table.
CREATE TABLE qso (
    n            INTEGER PRIMARY KEY,
    id           TEXT NOT NULL UNIQUE,
    station_call TEXT,
    operator     TEXT,
    call         TEXT,
    start_utc    INTEGER,                  -- Unix seconds, UTC
    end_utc      INTEGER,
    freq_hz      INTEGER,
    band         TEXT,
    mode         TEXT,
    submode      TEXT,
    rst_sent     TEXT,
    rst_rcvd     TEXT,
    name         TEXT,
    grid         TEXT,
    state        TEXT,
    county       TEXT,
    country      TEXT,
    cq_zone      TEXT,
    itu_zone     TEXT,
    park         TEXT,
    power        TEXT,
    comment      TEXT,
    session_id   TEXT,
    deleted      INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX qso_call ON qso (call);
CREATE INDEX qso_start ON qso (start_utc);
CREATE INDEX qso_match ON qso (station_call, call, band);

-- ADIF fields without their own column.
CREATE TABLE qso_extra (
    qso_n INTEGER NOT NULL,
    name  TEXT NOT NULL,                   -- ADIF field name, upper case
    value TEXT NOT NULL,
    PRIMARY KEY (qso_n, name)
) STRICT, WITHOUT ROWID;

-- Every record exactly as received. Written once, never edited.
CREATE TABLE qso_origin (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    qso_id      TEXT NOT NULL,
    batch_id    TEXT,
    source_file TEXT,
    imported_at INTEGER NOT NULL,
    raw         BLOB NOT NULL,             -- the record's bytes from the file
    encoding    TEXT NOT NULL
) STRICT;
CREATE INDEX qso_origin_qso ON qso_origin (qso_id);
CREATE TRIGGER qso_origin_no_update BEFORE UPDATE ON qso_origin
BEGIN SELECT RAISE(ABORT, 'qso_origin is write-once'); END;
CREATE TRIGGER qso_origin_no_delete BEFORE DELETE ON qso_origin
BEGIN SELECT RAISE(ABORT, 'qso_origin is write-once'); END;

-- Which change supplied each field's current value.
CREATE TABLE field_source (
    qso_n    INTEGER NOT NULL,
    field    TEXT NOT NULL,
    source   INTEGER NOT NULL CHECK (source IN (0, 1, 2)),
    device_n INTEGER NOT NULL,
    counter  INTEGER NOT NULL,
    PRIMARY KEY (qso_n, field)
) STRICT, WITHOUT ROWID;

-- Every edit, kept forever. A NULL value clears the field.
CREATE TABLE change (
    device_n INTEGER NOT NULL,
    counter  INTEGER NOT NULL,
    qso_n    INTEGER NOT NULL,
    field    TEXT NOT NULL,
    value    TEXT,
    source   INTEGER NOT NULL CHECK (source IN (0, 1, 2)),
    time_ms  INTEGER NOT NULL,             -- wall clock; recorded, never decides
    PRIMARY KEY (device_n, counter)
) STRICT, WITHOUT ROWID;
CREATE INDEX change_qso ON change (qso_n);

CREATE TABLE qso_alias (
    old_id       TEXT PRIMARY KEY,
    surviving_id TEXT NOT NULL
) STRICT;
CREATE INDEX qso_alias_surviving ON qso_alias (surviving_id);

CREATE TABLE activation (
    id           TEXT PRIMARY KEY,
    park         TEXT NOT NULL,
    state        TEXT,
    utc_date     TEXT NOT NULL,            -- YYYYMMDD
    station_call TEXT NOT NULL
) STRICT;

CREATE TABLE qso_activation (
    qso_n         INTEGER NOT NULL,
    activation_id TEXT NOT NULL,
    PRIMARY KEY (qso_n, activation_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE upload (
    qso_n      INTEGER NOT NULL,
    service    TEXT NOT NULL
               CHECK (service IN ('lotw', 'qrz', 'clublog', 'eqsl', 'hrdlog', 'hamqth')),
    status     TEXT NOT NULL
               CHECK (status IN ('pending', 'sent', 'accepted', 'failed', 'held')),
    updated_at INTEGER NOT NULL,
    detail     TEXT,
    PRIMARY KEY (qso_n, service)
) STRICT, WITHOUT ROWID;
CREATE INDEX upload_status ON upload (status, service);

CREATE TABLE import_batch (
    id              TEXT PRIMARY KEY,
    file_path       TEXT,
    imported_at     INTEGER NOT NULL,
    session_id      TEXT,
    upload_choice   INTEGER NOT NULL CHECK (upload_choice IN (0, 1)),
    count_new       INTEGER NOT NULL DEFAULT 0,
    count_duplicate INTEGER NOT NULL DEFAULT 0,
    count_review    INTEGER NOT NULL DEFAULT 0,
    count_problem   INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE call_cache (
    call       TEXT PRIMARY KEY,
    data       TEXT NOT NULL,
    fetched_at INTEGER NOT NULL
) STRICT;

-- QSOs held for review: an imported record close to another QSO. Both are in
-- the log; uploads for the new one are held until the review is resolved.
CREATE TABLE review (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    qso_id            TEXT NOT NULL,       -- the record that was imported
    other_id          TEXT NOT NULL,       -- the QSO it is close to
    reason            TEXT NOT NULL,
    seconds_apart     INTEGER,
    batch_id          TEXT,
    upload_on_resolve INTEGER NOT NULL CHECK (upload_on_resolve IN (0, 1)),
    status            TEXT NOT NULL DEFAULT 'open'
                      CHECK (status IN ('open', 'merged', 'kept')),
    created_at        INTEGER NOT NULL,
    resolved_at       INTEGER
) STRICT;
CREATE INDEX review_status ON review (status);
"#;

// Watched folders. These belong to this computer (the paths are its own), so
// they are settings, not log changes, and are never synced.
const V2: &str = r#"
CREATE TABLE watch_folder (
    id           TEXT PRIMARY KEY,
    path         TEXT NOT NULL UNIQUE,
    upload       INTEGER NOT NULL CHECK (upload IN (0, 1)),
    -- Used only for records with no STATION_CALLSIGN or OPERATOR.
    station_call TEXT NOT NULL,
    added_at     INTEGER NOT NULL,
    checked_at   INTEGER,
    error        TEXT
) STRICT;

-- How far each file has been read.
CREATE TABLE watch_file (
    folder_id    TEXT NOT NULL REFERENCES watch_folder (id) ON DELETE CASCADE,
    path         TEXT NOT NULL,
    -- Byte offset just after the last complete record read.
    position     INTEGER NOT NULL,
    -- A checksum of the bytes before `position`, to notice a replaced file.
    prefix_hash  TEXT NOT NULL,
    size         INTEGER NOT NULL,
    modified_ms  INTEGER,
    read_at      INTEGER NOT NULL,
    added        INTEGER NOT NULL DEFAULT 0,
    reviews      INTEGER NOT NULL DEFAULT 0,
    -- 1 while the file ends partway through a record.
    waiting      INTEGER NOT NULL DEFAULT 0 CHECK (waiting IN (0, 1)),
    error        TEXT,
    PRIMARY KEY (folder_id, path)
) STRICT, WITHOUT ROWID;
"#;

// QSOs waiting for a call lookup. Like watched folders, the queue belongs to
// this computer and is never synced; the values it fills in are.
const V3: &str = r#"
CREATE TABLE lookup_queue (
    qso_n     INTEGER PRIMARY KEY,
    -- 1 for lookups asked for in bulk, which wait behind new contacts.
    bulk      INTEGER NOT NULL CHECK (bulk IN (0, 1)),
    queued_at INTEGER NOT NULL,
    -- Failures for this QSO alone, not for a lost connection.
    attempts  INTEGER NOT NULL DEFAULT 0,
    next_at   INTEGER NOT NULL DEFAULT 0
) STRICT;
"#;

/// The newest schema version.
pub fn latest_version() -> i64 {
    MIGRATIONS.last().map(|m| m.version).unwrap_or(0)
}

/// What a migration run did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MigrationReport {
    pub from: i64,
    pub to: i64,
    /// Where the database was copied before migrating, if it was.
    pub backup: Option<PathBuf>,
}

/// Brings the database up to date, copying it first if it already has a
/// schema and a migration is due. `path` is `None` for in-memory databases.
pub async fn migrate(
    conn: &mut SqliteConnection,
    path: Option<&Path>,
    migrations: &[Migration],
) -> Result<MigrationReport, sqlx::Error> {
    let from: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut *conn)
        .await?;
    let to = migrations.last().map(|m| m.version).unwrap_or(0);
    let mut report = MigrationReport {
        from,
        to: from,
        backup: None,
    };
    let pending: Vec<_> = migrations.iter().filter(|m| m.version > from).collect();
    if pending.is_empty() {
        return Ok(report);
    }
    if from > 0 {
        if let Some(p) = path {
            let backup = backup_path(p, to);
            sqlx::query("VACUUM INTO ?")
                .bind(backup.to_string_lossy().into_owned())
                .execute(&mut *conn)
                .await?;
            report.backup = Some(backup);
        }
    }
    for m in pending {
        let mut tx = conn.begin().await?;
        sqlx::raw_sql(m.sql).execute(&mut *tx).await?;
        // PRAGMA can't take a bound parameter; the version is our own integer.
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "PRAGMA user_version = {}",
            m.version
        )))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        report.to = m.version;
    }
    Ok(report)
}

/// `log.sqlite` → `log.sqlite.before-v2.sqlite`, adding a number if taken.
fn backup_path(db: &Path, version: i64) -> PathBuf {
    let base = db.to_string_lossy();
    let mut p = PathBuf::from(format!("{base}.before-v{version}.sqlite"));
    let mut n = 2;
    while p.exists() {
        p = PathBuf::from(format!("{base}.before-v{version}-{n}.sqlite"));
        n += 1;
    }
    p
}
