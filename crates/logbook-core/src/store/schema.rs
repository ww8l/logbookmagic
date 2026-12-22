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
pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    sql: V1,
}];

const V1: &str = r#"
-- Settings for this device's log: device ID and logical counter.
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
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
    id           TEXT PRIMARY KEY,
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
    qso_id TEXT NOT NULL,
    name   TEXT NOT NULL,                  -- ADIF field name, upper case
    value  TEXT NOT NULL,
    PRIMARY KEY (qso_id, name)
) STRICT;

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
    qso_id    TEXT NOT NULL,
    field     TEXT NOT NULL,
    source    TEXT NOT NULL CHECK (source IN ('operator', 'import', 'lookup')),
    device_id TEXT NOT NULL,
    counter   INTEGER NOT NULL,
    PRIMARY KEY (qso_id, field)
) STRICT;

-- Every edit, kept forever. A NULL value clears the field.
CREATE TABLE change (
    device_id TEXT NOT NULL,
    counter   INTEGER NOT NULL,
    qso_id    TEXT NOT NULL,
    field     TEXT NOT NULL,
    value     TEXT,
    source    TEXT NOT NULL CHECK (source IN ('operator', 'import', 'lookup')),
    time_ms   INTEGER NOT NULL,            -- wall clock; recorded, never decides
    PRIMARY KEY (device_id, counter)
) STRICT;
CREATE INDEX change_qso ON change (qso_id, field);

CREATE TABLE qso_alias (
    old_id       TEXT PRIMARY KEY,
    surviving_id TEXT NOT NULL
) STRICT;

CREATE TABLE activation (
    id           TEXT PRIMARY KEY,
    park         TEXT NOT NULL,
    state        TEXT,
    utc_date     TEXT NOT NULL,            -- YYYYMMDD
    station_call TEXT NOT NULL
) STRICT;

CREATE TABLE qso_activation (
    qso_id        TEXT NOT NULL,
    activation_id TEXT NOT NULL,
    PRIMARY KEY (qso_id, activation_id)
) STRICT;

CREATE TABLE upload (
    qso_id     TEXT NOT NULL,
    service    TEXT NOT NULL
               CHECK (service IN ('lotw', 'qrz', 'clublog', 'eqsl', 'hrdlog', 'hamqth')),
    status     TEXT NOT NULL
               CHECK (status IN ('pending', 'sent', 'accepted', 'failed', 'held')),
    updated_at INTEGER NOT NULL,
    detail     TEXT,
    PRIMARY KEY (qso_id, service)
) STRICT;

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
