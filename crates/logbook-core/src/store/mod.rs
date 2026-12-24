//! The log database: one SQLite file per device.
//!
//! Every edit is a [`Change`]. The `qso` and `qso_extra` tables hold, for
//! each field, the value of the winning change:
//!
//! 1. An `operator` or `import` change always beats a `lookup` change.
//! 2. Otherwise the higher counter wins, and the higher device ID breaks a tie.
//!
//! Picking the highest of a set this way gives the same answer in any order
//! and with any repeats, which is what sync (step 1C) relies on. A change that
//! loses stays in the `change` table as history.
//!
//! Clearing a field is a change with no value. Cleared by the operator, it
//! still beats any lookup, so a lookup can't fill it again.

pub mod fields;
mod lookups;
mod ops;
pub mod schema;

use fields::{field_key, FieldKey, Kind};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, Sqlite, SqliteConnection, SqlitePool, Transaction};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

pub use lookups::{Applied, Queued};
pub use ops::{MatchRow, NewQso, Review, ReviewAction, Service, UploadStatus, SERVICES};
pub use schema::MigrationReport;

/// Where a value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// Typed or edited by hand.
    Operator,
    /// Read from an ADIF file.
    Import,
    /// Filled from a lookup service such as QRZ.
    Lookup,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Operator => "operator",
            Source::Import => "import",
            Source::Lookup => "lookup",
        }
    }

    /// The number stored in the database.
    fn code(self) -> i64 {
        match self {
            Source::Operator => 0,
            Source::Import => 1,
            Source::Lookup => 2,
        }
    }

    fn from_code(n: i64) -> Result<Source> {
        match n {
            0 => Ok(Source::Operator),
            1 => Ok(Source::Import),
            2 => Ok(Source::Lookup),
            _ => Err(StoreError::Invalid(format!("unknown source code {n}"))),
        }
    }

    /// Logged values (operator, import) outrank lookups whatever the counter.
    fn class(self) -> u8 {
        match self {
            Source::Lookup => 0,
            Source::Operator | Source::Import => 1,
        }
    }
}

impl FromStr for Source {
    type Err = StoreError;
    fn from_str(s: &str) -> std::result::Result<Self, StoreError> {
        match s {
            "operator" => Ok(Source::Operator),
            "import" => Ok(Source::Import),
            "lookup" => Ok(Source::Lookup),
            _ => Err(StoreError::Invalid(format!("unknown source {s:?}"))),
        }
    }
}

/// One edit to one field of one QSO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub device_id: String,
    /// Logical counter, unique per device. Never clock time.
    pub counter: i64,
    pub qso_id: String,
    /// Field key: a column such as `call`, or an extra such as `APP_X_Y`.
    pub field: String,
    /// The new value; `None` clears the field.
    pub value: Option<String>,
    pub source: Source,
    /// Wall-clock time in milliseconds, recorded but never used to decide.
    pub time_ms: i64,
}

impl Change {
    /// Ordering key: which of two changes to the same field wins.
    fn rank(&self) -> (u8, i64, &str) {
        (self.source.class(), self.counter, &self.device_id)
    }
}

/// Errors from the log database.
#[derive(Debug)]
pub enum StoreError {
    Db(sqlx::Error),
    /// A bad field key or value.
    Invalid(String),
    NotFound(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Db(e) => write!(f, "database error: {e}"),
            StoreError::Invalid(m) => write!(f, "{m}"),
            StoreError::NotFound(m) => write!(f, "not found: {m}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<sqlx::Error> for StoreError {
    fn from(e: sqlx::Error) -> Self {
        StoreError::Db(e)
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// A QSO's current values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Qso {
    pub id: String,
    /// Every field that has a value: column keys and extra ADIF names.
    /// Integers are shown as decimal text.
    pub fields: BTreeMap<String, String>,
    pub deleted: bool,
}

impl Qso {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(String::as_str)
    }
}

/// The record of where a field's value came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSource {
    pub source: Source,
    pub device_id: String,
    pub counter: i64,
}

/// An open log.
pub struct Log {
    pool: SqlitePool,
    device_id: String,
    device_n: i64,
    path: Option<PathBuf>,
    /// One import at a time, so two can't both add the same QSO.
    import_lock: tokio::sync::Mutex<()>,
    pub migration: MigrationReport,
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl Log {
    /// Opens (or creates) the log at `path` and brings its schema up to date.
    pub async fn open(path: &Path) -> Result<Log> {
        Self::open_with_migrations(path, schema::MIGRATIONS).await
    }

    /// Opens a fresh log in memory, for tests and checks that must not touch
    /// the real log.
    pub async fn open_in_memory() -> Result<Log> {
        let opts = SqliteConnectOptions::from_str("sqlite::memory:")?.foreign_keys(true);
        // One connection: each in-memory connection is its own database.
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(opts)
            .await?;
        Self::init(pool, None, schema::MIGRATIONS).await
    }

    #[doc(hidden)]
    pub async fn open_with_migrations(
        path: &Path,
        migrations: &[schema::Migration],
    ) -> Result<Log> {
        let opts = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            // Never lose a logged QSO to a power cut.
            .synchronous(SqliteSynchronous::Full)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await?;
        Self::init(pool, Some(path.to_path_buf()), migrations).await
    }

    async fn init(
        pool: SqlitePool,
        path: Option<PathBuf>,
        migrations: &[schema::Migration],
    ) -> Result<Log> {
        let mut conn = pool.acquire().await?;
        let migration = schema::migrate(&mut conn, path.as_deref(), migrations).await?;
        let device_id = match meta_get(&mut conn, "device_id").await? {
            Some(id) => id,
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                meta_set(&mut conn, "device_id", &id).await?;
                meta_set(&mut conn, "counter", "0").await?;
                id
            }
        };
        let device_n = device_n(&mut conn, &device_id).await?;
        drop(conn);
        Ok(Log {
            pool,
            device_id,
            device_n,
            path,
            import_lock: tokio::sync::Mutex::new(()),
            migration,
        })
    }

    /// This log's device ID.
    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    /// The database file, or `None` in memory.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Held while an import runs.
    pub(crate) async fn lock_imports(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.import_lock.lock().await
    }

    /// The connection pool, for other modules in this crate.
    pub(crate) fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Starts a transaction that will write. It takes the write lock at once:
    /// one that read first and then found another writer had been in would
    /// fail, and background work must never make logging a contact fail.
    pub(crate) async fn write_tx(&self) -> Result<Transaction<'static, Sqlite>> {
        Ok(self.pool.begin_with("BEGIN IMMEDIATE").await?)
    }

    pub async fn close(self) {
        self.pool.close().await;
    }

    /// Starts a session and returns its ID.
    pub async fn new_session(&self, radio: Option<&str>, software: Option<&str>) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO session (id, device_id, radio, software, started_at) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&self.device_id)
        .bind(radio)
        .bind(software)
        .bind(now_ms() / 1000)
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    /// Creates a QSO with the given field values, all from one source.
    /// Every QSO belongs to a session.
    pub async fn create_qso(
        &self,
        id: &str,
        session_id: &str,
        values: &[(&str, &str)],
        source: Source,
    ) -> Result<()> {
        let mut tx = self.write_tx().await?;
        if qso_n(&mut tx, id).await?.is_some() {
            return Err(StoreError::Invalid(format!("QSO {id} already exists")));
        }
        self.local_change(&mut tx, id, "session_id", Some(session_id), source)
            .await?;
        for (k, v) in values {
            self.local_change(&mut tx, id, k, Some(v), source).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Sets or clears one field by hand. The operator can change anything.
    pub async fn set_field(&self, qso_id: &str, field: &str, value: Option<&str>) -> Result<()> {
        let mut tx = self.write_tx().await?;
        require_qso(&mut tx, qso_id).await?;
        self.local_change(&mut tx, qso_id, field, value, Source::Operator)
            .await?;
        self.recheck_lookup(&mut tx, qso_id, &[field]).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Fills fields from a lookup. Only blank fields are filled: a logged
    /// value, or a field the operator cleared, is never replaced. Returns the
    /// keys that were filled.
    pub async fn fill_from_lookup(
        &self,
        qso_id: &str,
        values: &[(&str, &str)],
    ) -> Result<Vec<String>> {
        self.fill(qso_id, values, Source::Lookup).await
    }

    /// Fills fields from an imported duplicate: only blanks, or values that
    /// came from a lookup, are filled. Returns the keys that were filled.
    pub async fn fill_from_import(
        &self,
        qso_id: &str,
        values: &[(&str, &str)],
    ) -> Result<Vec<String>> {
        self.fill(qso_id, values, Source::Import).await
    }

    async fn fill(
        &self,
        qso_id: &str,
        values: &[(&str, &str)],
        source: Source,
    ) -> Result<Vec<String>> {
        let mut tx = self.write_tx().await?;
        let filled = self.fill_in(&mut tx, qso_id, values, source).await?;
        if source == Source::Import {
            let keys: Vec<&str> = filled.iter().map(String::as_str).collect();
            self.recheck_lookup(&mut tx, qso_id, &keys).await?;
        }
        tx.commit().await?;
        Ok(filled)
    }

    async fn fill_in(
        &self,
        tx: &mut SqliteConnection,
        qso_id: &str,
        values: &[(&str, &str)],
        source: Source,
    ) -> Result<Vec<String>> {
        let n = require_qso(tx, qso_id).await?;
        // One read for every field's source, then only the fills needed.
        let current: HashMap<String, i64> =
            sqlx::query("SELECT field, source FROM field_source WHERE qso_n = ?")
                .bind(n)
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .map(|r| (r.get(0), r.get(1)))
                .collect();
        let mut filled = Vec::new();
        for (k, v) in values {
            if v.is_empty() {
                continue;
            }
            let blank = match current.get(*k) {
                None => true,
                // A lookup value: an import replaces it, a newer lookup may too.
                Some(code) => Source::from_code(*code)? == Source::Lookup,
            };
            if blank {
                self.local_change(tx, qso_id, k, Some(v), source).await?;
                filled.push(k.to_string());
            }
        }
        Ok(filled)
    }

    /// Marks a QSO deleted. It stays in the database and can be restored.
    pub async fn delete_qso(&self, qso_id: &str) -> Result<()> {
        self.set_field(qso_id, "deleted", Some("1")).await
    }

    /// Restores a deleted QSO.
    pub async fn restore_qso(&self, qso_id: &str) -> Result<()> {
        self.set_field(qso_id, "deleted", Some("0")).await
    }

    /// Applies a change from another device (or this one). Applying the same
    /// change twice does nothing the second time. Returns true if it is now
    /// the field's winning value.
    pub async fn apply(&self, change: &Change) -> Result<bool> {
        let mut tx = self.write_tx().await?;
        let won = apply_change(&mut tx, change).await?;
        tx.commit().await?;
        Ok(won)
    }

    /// Reads a QSO's current values.
    pub async fn get_qso(&self, id: &str) -> Result<Option<Qso>> {
        let mut conn = self.pool.acquire().await?;
        read_qso(&mut conn, id).await
    }

    /// IDs of all QSOs, oldest first; deleted ones only if asked. QSOs merged
    /// into another are never listed.
    pub async fn qso_ids(&self, include_deleted: bool) -> Result<Vec<String>> {
        let sql = if include_deleted {
            "SELECT id FROM qso WHERE id NOT IN (SELECT old_id FROM qso_alias)
             ORDER BY start_utc, id"
        } else {
            "SELECT id FROM qso WHERE deleted = 0 AND id NOT IN (SELECT old_id FROM qso_alias)
             ORDER BY start_utc, id"
        };
        Ok(sqlx::query_scalar(sql).fetch_all(&self.pool).await?)
    }

    /// Where a field's current value came from.
    pub async fn field_source(&self, qso_id: &str, field: &str) -> Result<Option<FieldSource>> {
        let mut conn = self.pool.acquire().await?;
        let Some(n) = qso_n(&mut conn, qso_id).await? else {
            return Ok(None);
        };
        field_source_of(&mut conn, n, field).await
    }

    /// Every change to a QSO, by counter.
    pub async fn history(&self, qso_id: &str) -> Result<Vec<Change>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{CHANGE_SELECT} WHERE q.id = ? ORDER BY c.counter, d.id"
        )))
        .bind(qso_id)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(change_from_row).collect()
    }

    /// Every change in the log, for sync and tests.
    pub async fn all_changes(&self) -> Result<Vec<Change>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{CHANGE_SELECT} ORDER BY c.counter, d.id"
        )))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(change_from_row).collect()
    }

    /// Stores a record exactly as it was received. Origins are write-once.
    pub async fn add_origin(
        &self,
        qso_id: &str,
        batch_id: Option<&str>,
        source_file: Option<&str>,
        raw: &[u8],
        encoding: &str,
    ) -> Result<i64> {
        let r = sqlx::query(
            "INSERT INTO qso_origin (qso_id, batch_id, source_file, imported_at, raw, encoding)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(qso_id)
        .bind(batch_id)
        .bind(source_file)
        .bind(now_ms() / 1000)
        .bind(raw)
        .bind(encoding)
        .execute(&self.pool)
        .await?;
        Ok(r.last_insert_rowid())
    }

    /// The original records a QSO came from, including QSOs merged into it,
    /// oldest first.
    pub async fn origins(&self, qso_id: &str) -> Result<Vec<Vec<u8>>> {
        Ok(sqlx::query_scalar(
            "SELECT raw FROM qso_origin WHERE qso_id = ?
               OR qso_id IN (SELECT old_id FROM qso_alias WHERE surviving_id = ?)
             ORDER BY id",
        )
        .bind(qso_id)
        .bind(qso_id)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Records a change made on this device and applies it.
    async fn local_change(
        &self,
        conn: &mut SqliteConnection,
        qso_id: &str,
        field: &str,
        value: Option<&str>,
        source: Source,
    ) -> Result<()> {
        check_value(field, value)?;
        let counter = next_counter(conn).await?;
        let change = Change {
            device_id: self.device_id.clone(),
            counter,
            qso_id: qso_id.to_string(),
            field: field.to_string(),
            value: value.map(str::to_string),
            source,
            time_ms: now_ms(),
        };
        apply_change(conn, &change).await?;
        Ok(())
    }
}

const CHANGE_SELECT: &str = "SELECT d.id, c.counter, q.id, c.field, c.value, c.source, c.time_ms
     FROM change c JOIN device d ON d.n = c.device_n JOIN qso q ON q.n = c.qso_n";

/// Checks a field key and that integer fields hold integers.
fn check_value(field: &str, value: Option<&str>) -> Result<()> {
    let key =
        field_key(field).ok_or_else(|| StoreError::Invalid(format!("unknown field {field:?}")))?;
    if let (FieldKey::Column(c), Some(v)) = (key, value) {
        if c.kind == Kind::Integer && v.parse::<i64>().is_err() {
            return Err(StoreError::Invalid(format!(
                "{field} must be a whole number, not {v:?}"
            )));
        }
        if c.key == "deleted" && !matches!(v, "0" | "1") {
            return Err(StoreError::Invalid("deleted must be 0 or 1".into()));
        }
    }
    Ok(())
}

async fn meta_get(conn: &mut SqliteConnection, key: &str) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT value FROM meta WHERE key = ?")
        .bind(key)
        .fetch_optional(&mut *conn)
        .await?)
}

async fn meta_set(conn: &mut SqliteConnection, key: &str, value: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO meta (key, value) VALUES (?, ?)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The next logical counter for a change made here.
async fn next_counter(conn: &mut SqliteConnection) -> Result<i64> {
    let cur: i64 = meta_get(conn, "counter")
        .await?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let next = cur + 1;
    meta_set(conn, "counter", &next.to_string()).await?;
    Ok(next)
}

/// The local number for a device ID, adding it if new.
async fn device_n(conn: &mut SqliteConnection, id: &str) -> Result<i64> {
    sqlx::query("INSERT OR IGNORE INTO device (id) VALUES (?)")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    Ok(sqlx::query_scalar("SELECT n FROM device WHERE id = ?")
        .bind(id)
        .fetch_one(&mut *conn)
        .await?)
}

/// The local number for a QSO ID, if the QSO exists.
async fn qso_n(conn: &mut SqliteConnection, id: &str) -> Result<Option<i64>> {
    Ok(sqlx::query_scalar("SELECT n FROM qso WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?)
}

async fn require_qso(conn: &mut SqliteConnection, id: &str) -> Result<i64> {
    qso_n(conn, id)
        .await?
        .ok_or_else(|| StoreError::NotFound(format!("QSO {id}")))
}

async fn field_source_of(
    conn: &mut SqliteConnection,
    qso_n: i64,
    field: &str,
) -> Result<Option<FieldSource>> {
    let row = sqlx::query(
        "SELECT f.source, d.id, f.counter FROM field_source f JOIN device d ON d.n = f.device_n
         WHERE f.qso_n = ? AND f.field = ?",
    )
    .bind(qso_n)
    .bind(field)
    .fetch_optional(&mut *conn)
    .await?;
    row.map(|r| {
        Ok(FieldSource {
            source: Source::from_code(r.get(0))?,
            device_id: r.get(1),
            counter: r.get(2),
        })
    })
    .transpose()
}

fn change_from_row(r: &sqlx::sqlite::SqliteRow) -> Result<Change> {
    Ok(Change {
        device_id: r.get(0),
        counter: r.get(1),
        qso_id: r.get(2),
        field: r.get(3),
        value: r.get(4),
        source: Source::from_code(r.get(5))?,
        time_ms: r.get(6),
    })
}

/// Writes a winning value into `qso` or `qso_extra`.
async fn write_value(
    conn: &mut SqliteConnection,
    qso_n: i64,
    key: FieldKey<'_>,
    value: Option<&str>,
) -> Result<()> {
    match key {
        FieldKey::Column(col) => {
            // The column name comes from our own fixed list, never from input.
            let sql = format!("UPDATE qso SET {} = ? WHERE n = ?", col.key);
            let q = sqlx::query(sqlx::AssertSqlSafe(sql));
            let q = match (col.kind, col.key, value) {
                (_, "deleted", v) => q.bind(i64::from(v == Some("1"))),
                (Kind::Integer, _, Some(v)) => q.bind(v.parse::<i64>().ok()),
                (Kind::Integer, _, None) => q.bind(None::<i64>),
                (Kind::Text, _, v) => q.bind(v.map(str::to_string)),
            };
            q.bind(qso_n).execute(&mut *conn).await?;
        }
        FieldKey::Extra(name) => match value {
            Some(v) => {
                sqlx::query(
                    "INSERT INTO qso_extra (qso_n, name, value) VALUES (?, ?, ?)
                     ON CONFLICT (qso_n, name) DO UPDATE SET value = excluded.value",
                )
                .bind(qso_n)
                .bind(name)
                .bind(v)
                .execute(&mut *conn)
                .await?;
            }
            None => {
                sqlx::query("DELETE FROM qso_extra WHERE qso_n = ? AND name = ?")
                    .bind(qso_n)
                    .bind(name)
                    .execute(&mut *conn)
                    .await?;
            }
        },
    }
    Ok(())
}

/// Records a change and, if it wins, writes its value. Idempotent.
async fn apply_change(conn: &mut SqliteConnection, c: &Change) -> Result<bool> {
    let key = field_key(&c.field)
        .ok_or_else(|| StoreError::Invalid(format!("unknown field {:?}", c.field)))?;
    check_value(&c.field, c.value.as_deref())?;

    let dev = device_n(conn, &c.device_id).await?;
    sqlx::query("INSERT OR IGNORE INTO qso (id) VALUES (?)")
        .bind(&c.qso_id)
        .execute(&mut *conn)
        .await?;
    let qn = require_qso(conn, &c.qso_id).await?;

    let inserted = sqlx::query(
        "INSERT OR IGNORE INTO change (device_n, counter, qso_n, field, value, source, time_ms)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(dev)
    .bind(c.counter)
    .bind(qn)
    .bind(&c.field)
    .bind(&c.value)
    .bind(c.source.code())
    .bind(c.time_ms)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Ok(false); // seen before
    }

    // Keep this device's counter ahead of every change it has seen.
    let cur: i64 = meta_get(conn, "counter")
        .await?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if c.counter > cur {
        meta_set(conn, "counter", &c.counter.to_string()).await?;
    }

    if let Some(cur) = field_source_of(conn, qn, &c.field).await? {
        let cur_rank = (cur.source.class(), cur.counter, cur.device_id.as_str());
        if c.rank() <= cur_rank {
            return Ok(false);
        }
    }

    write_value(conn, qn, key, c.value.as_deref()).await?;
    sqlx::query(
        "INSERT INTO field_source (qso_n, field, source, device_n, counter) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (qso_n, field) DO UPDATE SET
           source = excluded.source, device_n = excluded.device_n, counter = excluded.counter",
    )
    .bind(qn)
    .bind(&c.field)
    .bind(c.source.code())
    .bind(dev)
    .bind(c.counter)
    .execute(&mut *conn)
    .await?;
    Ok(true)
}

fn qso_from_row(row: &sqlx::sqlite::SqliteRow, extras: Vec<(String, String)>) -> Result<Qso> {
    let mut fields = BTreeMap::new();
    let mut deleted = false;
    for col in fields::COLUMNS {
        let v: Option<String> = match col.kind {
            Kind::Integer => row
                .try_get::<Option<i64>, _>(col.key)?
                .map(|n| n.to_string()),
            Kind::Text => row.try_get(col.key)?,
        };
        if col.key == "deleted" {
            deleted = v.as_deref() == Some("1");
            continue;
        }
        if let Some(v) = v {
            fields.insert(col.key.to_string(), v);
        }
    }
    fields.extend(extras);
    Ok(Qso {
        id: row.try_get("id")?,
        fields,
        deleted,
    })
}

async fn read_qso(conn: &mut SqliteConnection, id: &str) -> Result<Option<Qso>> {
    let Some(row) = sqlx::query("SELECT * FROM qso WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    let n: i64 = row.try_get("n")?;
    let extras = sqlx::query("SELECT name, value FROM qso_extra WHERE qso_n = ?")
        .bind(n)
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|r| (r.get(0), r.get(1)))
        .collect();
    Ok(Some(qso_from_row(&row, extras)?))
}
