//! Bulk and import-related operations on the log: fast inserts of new QSOs,
//! merging duplicates, upload rows, import batches and the review list.

use super::fields::{self, Kind};
use super::{
    apply_change, field_source_of, next_counter, now_ms, qso_from_row, qso_n, read_qso,
    require_qso, Change, Log, Qso, Result, Source, StoreError,
};
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};
use std::collections::{HashMap, HashSet};

/// The upload services.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Service {
    Lotw,
    Qrz,
    ClubLog,
    Eqsl,
    HrdLog,
    HamQth,
}

pub const SERVICES: [Service; 6] = [
    Service::Lotw,
    Service::Qrz,
    Service::ClubLog,
    Service::Eqsl,
    Service::HrdLog,
    Service::HamQth,
];

impl Service {
    pub fn as_str(self) -> &'static str {
        match self {
            Service::Lotw => "lotw",
            Service::Qrz => "qrz",
            Service::ClubLog => "clublog",
            Service::Eqsl => "eqsl",
            Service::HrdLog => "hrdlog",
            Service::HamQth => "hamqth",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Service::Lotw => "LoTW",
            Service::Qrz => "QRZ",
            Service::ClubLog => "Club Log",
            Service::Eqsl => "eQSL",
            Service::HrdLog => "HRDLog.net",
            Service::HamQth => "HamQTH",
        }
    }

    /// The ADIF field that says a QSO was already sent to this service, when
    /// its value is `Y`.
    pub fn sent_field(self) -> &'static str {
        match self {
            Service::Lotw => "LOTW_QSL_SENT",
            Service::Qrz => "QRZCOM_QSO_UPLOAD_STATUS",
            Service::ClubLog => "CLUBLOG_QSO_UPLOAD_STATUS",
            Service::Eqsl => "EQSL_QSL_SENT",
            Service::HrdLog => "HRDLOG_QSO_UPLOAD_STATUS",
            Service::HamQth => "HAMQTH_QSO_UPLOAD_STATUS",
        }
    }

    fn parse(s: &str) -> Option<Service> {
        SERVICES.into_iter().find(|x| x.as_str() == s)
    }
}

/// Where a QSO stands with one service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UploadStatus {
    Pending,
    Sent,
    Accepted,
    Failed,
    Held,
}

impl UploadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            UploadStatus::Pending => "pending",
            UploadStatus::Sent => "sent",
            UploadStatus::Accepted => "accepted",
            UploadStatus::Failed => "failed",
            UploadStatus::Held => "held",
        }
    }

    fn parse(s: &str) -> Option<UploadStatus> {
        [
            UploadStatus::Pending,
            UploadStatus::Sent,
            UploadStatus::Accepted,
            UploadStatus::Failed,
            UploadStatus::Held,
        ]
        .into_iter()
        .find(|x| x.as_str() == s)
    }

    /// When two QSOs merge, the survivor keeps the furthest-along status. A
    /// hold beats pending, so a merge never starts an upload by surprise.
    fn merge_rank(self) -> u8 {
        match self {
            UploadStatus::Accepted => 5,
            UploadStatus::Sent => 4,
            UploadStatus::Held => 3,
            UploadStatus::Failed => 2,
            UploadStatus::Pending => 1,
        }
    }
}

/// Detail written on uploads held until a review is resolved.
const REVIEW_HOLD: &str = "review";

/// A QSO to insert in bulk. The caller has checked that its ID is new.
#[derive(Debug, Clone)]
pub struct NewQso {
    pub id: String,
    /// Field keys and values. Empty values are skipped.
    pub values: Vec<(String, String)>,
    /// The record as received, and its encoding.
    pub origin: Option<(Vec<u8>, &'static str)>,
    /// One status per service. `held_for_review` adds the review detail.
    pub uploads: Vec<(Service, UploadStatus)>,
    pub held_for_review: bool,
}

/// A review list entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub id: i64,
    pub qso_id: String,
    pub other_id: String,
    pub reason: String,
    pub seconds_apart: Option<i64>,
    pub batch_id: Option<String>,
    pub upload_on_resolve: bool,
}

/// How a review is resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewAction {
    /// They are one contact: merge them.
    Merge,
    /// They are two contacts: keep both.
    KeepBoth,
}

/// A QSO's fields used for duplicate matching.
#[derive(Debug, Clone)]
pub struct MatchRow {
    pub id: String,
    pub station_call: Option<String>,
    pub call: Option<String>,
    pub band: Option<String>,
    pub mode: Option<String>,
    pub submode: Option<String>,
    pub start_utc: Option<i64>,
    pub park: Option<String>,
}

/// SQLite allows at most 32,766 bound values in one statement.
const MAX_BINDS: usize = 30_000;

const QSO_COLUMNS: &str = "id, station_call, operator, call, start_utc, end_utc, freq_hz, band, \
    mode, submode, rst_sent, rst_rcvd, name, grid, state, county, country, cq_zone, itu_zone, \
    park, power, comment, session_id, deleted";

impl Log {
    /// Inserts brand-new QSOs quickly, all from one source, with their
    /// origins and upload rows. Each value is still recorded as a change.
    pub async fn insert_new_qsos(
        &self,
        items: &[NewQso],
        source: Source,
        batch_id: Option<&str>,
        source_file: Option<&str>,
    ) -> Result<()> {
        let now = now_ms();
        for chunk in items.chunks(2000) {
            let mut tx = self.write_tx().await?;
            let mut counter: i64 = super::meta_get(&mut tx, "counter")
                .await?
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let mut rows = Rows::default();
            for q in chunk {
                insert_one(&mut tx, q, &mut rows).await?;
            }
            write_rows(
                &mut tx,
                &rows,
                source,
                self.device_n,
                &mut counter,
                now,
                batch_id,
                source_file,
            )
            .await?;
            super::meta_set(&mut tx, "counter", &counter.to_string()).await?;
            tx.commit().await?;
        }
        Ok(())
    }

    /// The surviving ID for `id`, following merges.
    pub async fn resolve_id(&self, id: &str) -> Result<String> {
        let mut conn = self.pool.acquire().await?;
        resolve(&mut conn, id).await
    }

    /// Every QSO ID ever used here, and where merged ones went.
    pub async fn known_ids(&self) -> Result<(HashSet<String>, HashMap<String, String>)> {
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM qso")
            .fetch_all(&self.pool)
            .await?;
        let aliases = sqlx::query("SELECT old_id, surviving_id FROM qso_alias")
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(|r| (r.get(0), r.get(1)))
            .collect();
        Ok((ids.into_iter().collect(), aliases))
    }

    /// Fields for duplicate matching, for every live QSO.
    pub async fn match_rows(&self) -> Result<Vec<MatchRow>> {
        let rows = sqlx::query(
            "SELECT id, station_call, call, band, mode, submode, start_utc, park FROM qso
             WHERE deleted = 0 AND id NOT IN (SELECT old_id FROM qso_alias)",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| MatchRow {
                id: r.get(0),
                station_call: r.get(1),
                call: r.get(2),
                band: r.get(3),
                mode: r.get(4),
                submode: r.get(5),
                start_utc: r.get(6),
                park: r.get(7),
            })
            .collect())
    }

    /// Adds an original record to a QSO unless the same bytes are already
    /// stored for it. Returns true if it was added.
    pub async fn add_origin_once(
        &self,
        qso_id: &str,
        batch_id: Option<&str>,
        source_file: Option<&str>,
        raw: &[u8],
        encoding: &str,
    ) -> Result<bool> {
        let mut conn = self.pool.acquire().await?;
        let survivor = resolve(&mut conn, qso_id).await?;
        let exists: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM qso_origin WHERE raw = ? AND (qso_id = ?
               OR qso_id IN (SELECT old_id FROM qso_alias WHERE surviving_id = ?)) LIMIT 1",
        )
        .bind(raw)
        .bind(&survivor)
        .bind(&survivor)
        .fetch_optional(&mut *conn)
        .await?;
        if exists.is_some() {
            return Ok(false);
        }
        drop(conn);
        self.add_origin(&survivor, batch_id, source_file, raw, encoding)
            .await?;
        Ok(true)
    }

    /// Merges two QSOs that are one contact. The smaller ID survives, so every
    /// device picks the same one. The loser only fills the survivor's blanks;
    /// its conflicting values stay in its history and origin. Returns the
    /// surviving ID.
    pub async fn merge(&self, a: &str, b: &str) -> Result<String> {
        let mut tx = self.write_tx().await?;
        let a = resolve(&mut tx, a).await?;
        let b = resolve(&mut tx, b).await?;
        if a == b {
            return Ok(a);
        }
        require_qso(&mut tx, &a).await?;
        require_qso(&mut tx, &b).await?;
        let (survivor, loser) = if a < b { (a, b) } else { (b, a) };
        let sn = require_qso(&mut tx, &survivor).await?;
        let ln = require_qso(&mut tx, &loser).await?;

        let mut filled: Vec<&str> = Vec::new();
        let loser_qso = read_qso(&mut tx, &loser).await?.expect("checked above");
        for (field, value) in &loser_qso.fields {
            if field == "session_id" {
                continue;
            }
            let Some(ls) = field_source_of(&mut tx, ln, field).await? else {
                continue;
            };
            let fill = match field_source_of(&mut tx, sn, field).await? {
                None => true,
                Some(s) => s.source == Source::Lookup && ls.source != Source::Lookup,
            };
            if fill {
                let counter = next_counter(&mut tx).await?;
                apply_change(
                    &mut tx,
                    &Change {
                        device_id: self.device_id.clone(),
                        counter,
                        qso_id: survivor.clone(),
                        field: field.clone(),
                        value: Some(value.clone()),
                        source: ls.source,
                        time_ms: now_ms(),
                    },
                )
                .await?;
                filled.push(field);
            }
        }
        self.merge_lookup(&mut tx, &survivor, sn, ln, &filled)
            .await?;

        // Uploads: the survivor keeps the furthest-along status per service.
        let loser_ups = sqlx::query("SELECT service, status, detail FROM upload WHERE qso_n = ?")
            .bind(ln)
            .fetch_all(&mut *tx)
            .await?;
        for r in loser_ups {
            let service: String = r.get(0);
            let status: String = r.get(1);
            let detail: Option<String> = r.get(2);
            let theirs = UploadStatus::parse(&status).unwrap_or(UploadStatus::Held);
            let mine: Option<String> =
                sqlx::query_scalar("SELECT status FROM upload WHERE qso_n = ? AND service = ?")
                    .bind(sn)
                    .bind(&service)
                    .fetch_optional(&mut *tx)
                    .await?;
            let take = match mine.as_deref().and_then(UploadStatus::parse) {
                None => true,
                Some(m) => theirs.merge_rank() > m.merge_rank(),
            };
            if take {
                sqlx::query(
                    "INSERT INTO upload (qso_n, service, status, updated_at, detail)
                     VALUES (?, ?, ?, ?, ?)
                     ON CONFLICT (qso_n, service) DO UPDATE SET
                       status = excluded.status, updated_at = excluded.updated_at,
                       detail = excluded.detail",
                )
                .bind(sn)
                .bind(&service)
                .bind(&status)
                .bind(now_ms() / 1000)
                .bind(detail)
                .execute(&mut *tx)
                .await?;
            }
        }
        sqlx::query("DELETE FROM upload WHERE qso_n = ?")
            .bind(ln)
            .execute(&mut *tx)
            .await?;

        // Keep aliases flat: anything that pointed at the loser now points at
        // the survivor.
        sqlx::query("UPDATE qso_alias SET surviving_id = ? WHERE surviving_id = ?")
            .bind(&survivor)
            .bind(&loser)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO qso_alias (old_id, surviving_id) VALUES (?, ?)")
            .bind(&loser)
            .bind(&survivor)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(survivor)
    }

    /// Upload rows for a QSO.
    pub async fn uploads(&self, qso_id: &str) -> Result<Vec<(Service, UploadStatus)>> {
        let rows =
            sqlx::query("SELECT u.service, u.status FROM upload u JOIN qso q ON q.n = u.qso_n WHERE q.id = ? ORDER BY u.service")
                .bind(qso_id)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .into_iter()
            .filter_map(|r| {
                Some((
                    Service::parse(&r.get::<String, _>(0))?,
                    UploadStatus::parse(&r.get::<String, _>(1))?,
                ))
            })
            .collect())
    }

    /// How many live QSOs have each upload status, per service.
    pub async fn upload_counts(&self) -> Result<Vec<(Service, UploadStatus, i64)>> {
        let rows = sqlx::query(
            "SELECT service, status, COUNT(*) FROM upload
             WHERE qso_n IN (SELECT n FROM qso WHERE deleted = 0)
             GROUP BY service, status ORDER BY service, status",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|r| {
                Some((
                    Service::parse(&r.get::<String, _>(0))?,
                    UploadStatus::parse(&r.get::<String, _>(1))?,
                    r.get(2),
                ))
            })
            .collect())
    }

    /// Records an import batch.
    #[allow(clippy::too_many_arguments)]
    pub async fn record_batch(
        &self,
        id: &str,
        file_path: Option<&str>,
        session_id: &str,
        upload: bool,
        new: i64,
        duplicate: i64,
        review: i64,
        problem: i64,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO import_batch (id, file_path, imported_at, session_id, upload_choice,
               count_new, count_duplicate, count_review, count_problem)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(file_path)
        .bind(now_ms() / 1000)
        .bind(session_id)
        .bind(i64::from(upload))
        .bind(new)
        .bind(duplicate)
        .bind(review)
        .bind(problem)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Adds a review list entry.
    pub async fn add_review(
        &self,
        qso_id: &str,
        other_id: &str,
        reason: &str,
        seconds_apart: Option<i64>,
        batch_id: Option<&str>,
        upload_on_resolve: bool,
    ) -> Result<i64> {
        let r = sqlx::query(
            "INSERT INTO review (qso_id, other_id, reason, seconds_apart, batch_id,
               upload_on_resolve, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(qso_id)
        .bind(other_id)
        .bind(reason)
        .bind(seconds_apart)
        .bind(batch_id)
        .bind(i64::from(upload_on_resolve))
        .bind(now_ms() / 1000)
        .execute(&self.pool)
        .await?;
        Ok(r.last_insert_rowid())
    }

    /// Open review list entries, oldest first.
    pub async fn open_reviews(&self) -> Result<Vec<Review>> {
        let rows = sqlx::query(
            "SELECT id, qso_id, other_id, reason, seconds_apart, batch_id, upload_on_resolve
             FROM review WHERE status = 'open' ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| Review {
                id: r.get(0),
                qso_id: r.get(1),
                other_id: r.get(2),
                reason: r.get(3),
                seconds_apart: r.get(4),
                batch_id: r.get(5),
                upload_on_resolve: r.get::<i64, _>(6) == 1,
            })
            .collect())
    }

    /// Resolves a review. Uploads held for it are released to pending if the
    /// import allowed uploads, or stay held if not. Returns the surviving ID
    /// of the reviewed QSO.
    pub async fn resolve_review(&self, review_id: i64, action: ReviewAction) -> Result<String> {
        let r = self
            .open_reviews()
            .await?
            .into_iter()
            .find(|r| r.id == review_id)
            .ok_or_else(|| StoreError::NotFound(format!("open review {review_id}")))?;

        // Release the review hold first, so a merge sees real statuses.
        let qso = self.resolve_id(&r.qso_id).await?;
        let release = if r.upload_on_resolve {
            "pending"
        } else {
            "held"
        };
        sqlx::query(
            "UPDATE upload SET status = ?, detail = NULL, updated_at = ?
             WHERE qso_n = (SELECT n FROM qso WHERE id = ?) AND status = 'held' AND detail = ?",
        )
        .bind(release)
        .bind(now_ms() / 1000)
        .bind(&qso)
        .bind(REVIEW_HOLD)
        .execute(&self.pool)
        .await?;

        let (survivor, status) = match action {
            ReviewAction::Merge => (self.merge(&r.qso_id, &r.other_id).await?, "merged"),
            ReviewAction::KeepBoth => (qso, "kept"),
        };
        sqlx::query("UPDATE review SET status = ?, resolved_at = ? WHERE id = ?")
            .bind(status)
            .bind(now_ms() / 1000)
            .bind(review_id)
            .execute(&self.pool)
            .await?;
        Ok(survivor)
    }

    /// Resolves every open review the same way. Returns how many.
    pub async fn resolve_all_reviews(&self, action: ReviewAction) -> Result<usize> {
        let open = self.open_reviews().await?;
        for r in &open {
            self.resolve_review(r.id, action).await?;
        }
        Ok(open.len())
    }

    /// Every live QSO, oldest first, for export and lists.
    pub async fn all_qsos(&self) -> Result<Vec<Qso>> {
        self.qsos_between(None, None).await
    }

    /// Live QSOs that started from `from_utc` up to but not including
    /// `to_utc` (Unix seconds), oldest first. A missing end is open.
    pub async fn qsos_between(
        &self,
        from_utc: Option<i64>,
        to_utc: Option<i64>,
    ) -> Result<Vec<Qso>> {
        let rows = sqlx::query(
            "SELECT * FROM qso
             WHERE deleted = 0 AND id NOT IN (SELECT old_id FROM qso_alias)
             AND (?1 IS NULL OR start_utc >= ?1) AND (?2 IS NULL OR start_utc < ?2)
             ORDER BY start_utc, id",
        )
        .bind(from_utc)
        .bind(to_utc)
        .fetch_all(&self.pool)
        .await?;
        let mut extras: HashMap<i64, Vec<(String, String)>> = HashMap::new();
        let xs = sqlx::query("SELECT qso_n, name, value FROM qso_extra")
            .fetch_all(&self.pool)
            .await?;
        for r in xs {
            extras
                .entry(r.get(0))
                .or_default()
                .push((r.get(1), r.get(2)));
        }
        rows.iter()
            .map(|row| {
                let n: i64 = row.get("n");
                qso_from_row(row, extras.remove(&n).unwrap_or_default())
            })
            .collect()
    }

    /// How many QSOs [`Self::qsos_between`] would return.
    pub async fn count_between(&self, from_utc: Option<i64>, to_utc: Option<i64>) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM qso
             WHERE deleted = 0 AND id NOT IN (SELECT old_id FROM qso_alias)
             AND (?1 IS NULL OR start_utc >= ?1) AND (?2 IS NULL OR start_utc < ?2)",
        )
        .bind(from_utc)
        .bind(to_utc)
        .fetch_one(&self.pool)
        .await?)
    }

    /// How many live QSOs the log holds.
    pub async fn qso_count(&self) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM qso WHERE deleted = 0
             AND id NOT IN (SELECT old_id FROM qso_alias)",
        )
        .fetch_one(&self.pool)
        .await?)
    }
}

async fn resolve(conn: &mut SqliteConnection, id: &str) -> Result<String> {
    let s: Option<String> =
        sqlx::query_scalar("SELECT surviving_id FROM qso_alias WHERE old_id = ?")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
    Ok(s.unwrap_or_else(|| id.to_string()))
}

/// Rows gathered for a batch of new QSOs, written a few statements at a time.
#[derive(Default)]
struct Rows {
    /// qso_n, field, value: one change and one field source each.
    values: Vec<(i64, String, String)>,
    extras: Vec<(i64, String, String)>,
    origins: Vec<(String, Vec<u8>, &'static str)>,
    uploads: Vec<(i64, &'static str, &'static str, Option<&'static str>)>,
}

/// Inserts one QSO row and gathers its other rows.
async fn insert_one(conn: &mut SqliteConnection, q: &NewQso, rows: &mut Rows) -> Result<()> {
    if qso_n(conn, &q.id).await?.is_some() {
        return Err(StoreError::Invalid(format!("QSO {} already exists", q.id)));
    }
    // Sort values into columns and extras, checking each.
    let mut cols: HashMap<&str, &str> = HashMap::new();
    let mut extras: Vec<(&str, &str)> = Vec::new();
    for (k, v) in &q.values {
        if v.is_empty() {
            continue;
        }
        super::check_value(k, Some(v))?;
        match fields::field_key(k) {
            Some(fields::FieldKey::Column(c)) => {
                cols.insert(c.key, v);
            }
            Some(fields::FieldKey::Extra(_)) => extras.push((k, v)),
            None => unreachable!("checked"),
        }
    }

    let mut b = QueryBuilder::<Sqlite>::new(format!("INSERT INTO qso ({QSO_COLUMNS}) VALUES ("));
    let mut sep = b.separated(", ");
    sep.push_bind(q.id.clone());
    for col in fields::COLUMNS {
        let v = cols.get(col.key).copied();
        match (col.kind, col.key) {
            (_, "deleted") => sep.push_bind(i64::from(v == Some("1"))),
            (Kind::Integer, _) => sep.push_bind(v.and_then(|s| s.parse::<i64>().ok())),
            (Kind::Text, _) => sep.push_bind(v.map(str::to_string)),
        };
    }
    b.push(") RETURNING n");
    let n: i64 = b.build_query_scalar().fetch_one(&mut *conn).await?;

    for (k, v) in cols
        .iter()
        .map(|(k, v)| (*k, *v))
        .chain(extras.iter().copied())
    {
        rows.values.push((n, k.to_string(), v.to_string()));
    }
    for (k, v) in extras {
        rows.extras.push((n, k.to_string(), v.to_string()));
    }
    if let Some((raw, enc)) = &q.origin {
        rows.origins.push((q.id.clone(), raw.clone(), enc));
    }
    for (service, status) in &q.uploads {
        let detail = (q.held_for_review && *status == UploadStatus::Held).then_some(REVIEW_HOLD);
        rows.uploads
            .push((n, service.as_str(), status.as_str(), detail));
    }
    Ok(())
}

/// Writes gathered rows with multi-row inserts.
#[allow(clippy::too_many_arguments)]
async fn write_rows(
    conn: &mut SqliteConnection,
    rows: &Rows,
    source: Source,
    device_n: i64,
    counter: &mut i64,
    now: i64,
    batch_id: Option<&str>,
    source_file: Option<&str>,
) -> Result<()> {
    let first = *counter + 1;
    *counter += rows.values.len() as i64;
    let per = MAX_BINDS / 7;

    for (i, chunk) in rows.values.chunks(per).enumerate() {
        let base = first + (i * per) as i64;
        let mut b = QueryBuilder::<Sqlite>::new(
            "INSERT INTO change (device_n, counter, qso_n, field, value, source, time_ms) ",
        );
        b.push_values(chunk.iter().enumerate(), |mut r, (j, (n, f, v))| {
            r.push_bind(device_n)
                .push_bind(base + j as i64)
                .push_bind(*n)
                .push_bind(f.clone())
                .push_bind(v.clone())
                .push_bind(source.code())
                .push_bind(now);
        });
        b.build().execute(&mut *conn).await?;

        let mut b = QueryBuilder::<Sqlite>::new(
            "INSERT INTO field_source (qso_n, field, source, device_n, counter) ",
        );
        b.push_values(chunk.iter().enumerate(), |mut r, (j, (n, f, _))| {
            r.push_bind(*n)
                .push_bind(f.clone())
                .push_bind(source.code())
                .push_bind(device_n)
                .push_bind(base + j as i64);
        });
        b.build().execute(&mut *conn).await?;
    }
    for chunk in rows.extras.chunks(MAX_BINDS / 3) {
        let mut b = QueryBuilder::<Sqlite>::new("INSERT INTO qso_extra (qso_n, name, value) ");
        b.push_values(chunk, |mut r, (n, k, v)| {
            r.push_bind(*n).push_bind(k.clone()).push_bind(v.clone());
        });
        b.build().execute(&mut *conn).await?;
    }
    for chunk in rows.origins.chunks(MAX_BINDS / 6) {
        let mut b = QueryBuilder::<Sqlite>::new(
            "INSERT INTO qso_origin (qso_id, batch_id, source_file, imported_at, raw, encoding) ",
        );
        b.push_values(chunk, |mut r, (id, raw, enc)| {
            r.push_bind(id.clone())
                .push_bind(batch_id.map(str::to_string))
                .push_bind(source_file.map(str::to_string))
                .push_bind(now / 1000)
                .push_bind(raw.clone())
                .push_bind(*enc);
        });
        b.build().execute(&mut *conn).await?;
    }
    for chunk in rows.uploads.chunks(MAX_BINDS / 5) {
        let mut b = QueryBuilder::<Sqlite>::new(
            "INSERT INTO upload (qso_n, service, status, updated_at, detail) ",
        );
        b.push_values(chunk, |mut r, (n, s, st, d)| {
            r.push_bind(*n)
                .push_bind(*s)
                .push_bind(*st)
                .push_bind(now / 1000)
                .push_bind(*d);
        });
        b.build().execute(&mut *conn).await?;
    }
    Ok(())
}
