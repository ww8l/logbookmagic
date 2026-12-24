//! The lookup queue and the cache of lookup results.

use super::{field_source_of, now_ms, qso_n, read_qso, require_qso, Log, Qso, Result, Source};
use crate::lookup::{self, Station};
use sqlx::{Row, SqliteConnection};
use std::collections::BTreeMap;

/// A QSO waiting for a lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued {
    pub qso: Qso,
    pub attempts: i64,
}

/// What came of offering a lookup result to a QSO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// These fields were filled (perhaps none).
    Done(Vec<String>),
    /// The call was edited meanwhile, so the result is for another station.
    CallChanged,
}

impl Log {
    /// Queues QSOs for a lookup. `bulk` ones wait behind new contacts. Asking
    /// again for a QSO that is already waiting only moves it forward.
    pub async fn queue_lookups(&self, ids: &[&str], bulk: bool) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut tx = self.write_tx().await?;
        for id in ids {
            if let Some(n) = qso_n(&mut tx, id).await? {
                enqueue(&mut tx, n, bulk).await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    /// How many QSOs are waiting for a lookup.
    pub async fn lookups_waiting(&self) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM lookup_queue JOIN qso ON n = qso_n WHERE deleted = 0",
        )
        .fetch_one(&self.pool)
        .await?)
    }

    /// The next QSO to look up: new contacts first, newest first.
    pub async fn next_lookup(&self) -> Result<Option<Queued>> {
        let mut conn = self.pool.acquire().await?;
        let row = sqlx::query(
            "SELECT q.id, l.attempts FROM lookup_queue l JOIN qso q ON q.n = l.qso_n
             WHERE l.next_at <= ? ORDER BY l.bulk, l.queued_at DESC, l.qso_n DESC LIMIT 1",
        )
        .bind(now_ms() / 1000)
        .fetch_optional(&mut *conn)
        .await?;
        let Some(row) = row else { return Ok(None) };
        let id: String = row.get(0);
        Ok(read_qso(&mut conn, &id).await?.map(|qso| Queued {
            qso,
            attempts: row.get(1),
        }))
    }

    /// Takes a QSO off the queue.
    pub async fn drop_lookup(&self, qso_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM lookup_queue WHERE qso_n = (SELECT n FROM qso WHERE id = ?)")
            .bind(qso_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Puts one QSO's lookup off for a while after it failed.
    pub async fn postpone_lookup(&self, qso_id: &str, seconds: i64) -> Result<()> {
        sqlx::query(
            "UPDATE lookup_queue SET attempts = attempts + 1, next_at = ?
             WHERE qso_n = (SELECT n FROM qso WHERE id = ?)",
        )
        .bind(now_ms() / 1000 + seconds)
        .bind(qso_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Fills a QSO's blanks from a station's details and takes it off the
    /// queue. `looked_up` is the call the details were fetched for.
    pub async fn apply_station(
        &self,
        qso_id: &str,
        looked_up: &str,
        station: &Station,
    ) -> Result<Applied> {
        let mut tx = self.write_tx().await?;
        let n = require_qso(&mut tx, qso_id).await?;
        let Some(qso) = read_qso(&mut tx, qso_id).await? else {
            return Ok(Applied::Done(Vec::new()));
        };
        let call = qso.get("call").and_then(lookup::lookup_call);
        if call.as_deref() != Some(looked_up) {
            return Ok(Applied::CallChanged);
        }
        let logged = logged_fields(&mut tx, n, &qso).await?;
        let values = lookup::values_for(&logged, station);
        let new: Vec<(&str, &str)> = values
            .iter()
            .filter(|(k, v)| qso.get(k) != Some(v.as_str()))
            .map(|(k, v)| (*k, v.as_str()))
            .collect();
        let filled = self.fill_in(&mut tx, qso_id, &new, Source::Lookup).await?;
        sqlx::query("DELETE FROM lookup_queue WHERE qso_n = ?")
            .bind(n)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Applied::Done(filled))
    }

    /// A cached result no older than its limit: `Some(None)` means the
    /// service doesn't know the call.
    pub async fn cached_station(&self, call: &str) -> Result<Option<Option<Station>>> {
        let row = sqlx::query("SELECT data, fetched_at FROM call_cache WHERE call = ?")
            .bind(call)
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else { return Ok(None) };
        // A result that can't be read is simply fetched again.
        let Ok(station) = serde_json::from_str::<Option<Station>>(row.get(0)) else {
            return Ok(None);
        };
        let days = match station {
            Some(_) => lookup::CACHE_DAYS,
            None => lookup::NOT_FOUND_CACHE_DAYS,
        };
        let age = now_ms() / 1000 - row.get::<i64, _>(1);
        Ok((0..days * 86_400).contains(&age).then_some(station))
    }

    pub async fn cache_station(&self, call: &str, station: Option<&Station>) -> Result<()> {
        let data = serde_json::to_string(&station).expect("plain strings always serialize");
        sqlx::query(
            "INSERT INTO call_cache (call, data, fetched_at) VALUES (?, ?, ?)
             ON CONFLICT (call) DO UPDATE SET
               data = excluded.data, fetched_at = excluded.fetched_at",
        )
        .bind(call)
        .bind(data)
        .bind(now_ms() / 1000)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// After logged values change, withdraws looked-up values that may no
    /// longer be right and queues a fresh lookup. A new call means a different
    /// station; a new park or place may mean the station isn't at home.
    pub(super) async fn recheck_lookup(
        &self,
        tx: &mut SqliteConnection,
        qso_id: &str,
        changed: &[&str],
    ) -> Result<()> {
        let new_call = changed.contains(&"call");
        if !new_call && !changed.iter().any(|k| lookup::PLACE_KEYS.contains(k)) {
            return Ok(());
        }
        let n = require_qso(tx, qso_id).await?;
        let mut was_looked_up = false;
        for key in lookup::FILLED_KEYS {
            let source = field_source_of(tx, n, key).await?;
            if source.is_none_or(|s| s.source != Source::Lookup) {
                continue;
            }
            was_looked_up = true;
            let blank: Option<i64> = sqlx::query_scalar(
                "SELECT 1 FROM change c JOIN field_source f
                     ON f.qso_n = c.qso_n AND f.field = c.field
                       AND f.device_n = c.device_n AND f.counter = c.counter
                     WHERE c.qso_n = ? AND c.field = ? AND c.value IS NULL",
            )
            .bind(n)
            .bind(key)
            .fetch_optional(&mut *tx)
            .await?;
            if blank.is_none() && (new_call || lookup::LOCATION_KEYS.contains(&key)) {
                self.local_change(tx, qso_id, key, None, Source::Lookup)
                    .await?;
            }
        }
        let start: Option<i64> = sqlx::query_scalar("SELECT start_utc FROM qso WHERE n = ?")
            .bind(n)
            .fetch_one(&mut *tx)
            .await?;
        let recent = start.is_some_and(|s| lookup::is_recent(&s.to_string()));
        if was_looked_up || (new_call && recent) {
            enqueue(tx, n, false).await?;
        }
        Ok(())
    }

    /// After a merge, settles the survivor's looked-up values. Those that came
    /// from the other QSO, or no longer fit, are worked out again.
    pub(super) async fn merge_lookup(
        &self,
        tx: &mut SqliteConnection,
        survivor: &str,
        survivor_n: i64,
        loser_n: i64,
        filled: &[&str],
    ) -> Result<()> {
        let waiting = sqlx::query("DELETE FROM lookup_queue WHERE qso_n = ?")
            .bind(loser_n)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if waiting > 0 {
            enqueue(tx, survivor_n, false).await?;
        }
        self.recheck_lookup(tx, survivor, filled).await
    }
}

async fn enqueue(conn: &mut SqliteConnection, n: i64, bulk: bool) -> Result<()> {
    sqlx::query(
        "INSERT INTO lookup_queue (qso_n, bulk, queued_at) VALUES (?, ?, ?)
         ON CONFLICT (qso_n) DO UPDATE SET
           bulk = MIN(bulk, excluded.bulk), attempts = 0, next_at = 0",
    )
    .bind(n)
    .bind(i64::from(bulk))
    .bind(now_ms() / 1000)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The values that were logged, leaving out any that came from a lookup.
async fn logged_fields(
    conn: &mut SqliteConnection,
    n: i64,
    qso: &Qso,
) -> Result<BTreeMap<String, String>> {
    let looked_up: Vec<String> =
        sqlx::query_scalar("SELECT field FROM field_source WHERE qso_n = ? AND source = ?")
            .bind(n)
            .bind(Source::Lookup.code())
            .fetch_all(&mut *conn)
            .await?;
    let mut fields = qso.fields.clone();
    fields.retain(|k, _| !looked_up.contains(k));
    Ok(fields)
}
