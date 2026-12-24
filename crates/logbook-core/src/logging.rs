//! Day-to-day logging: listing and searching the log, earlier contacts with a
//! station, and logging a contact typed by hand.

use crate::adif::{band_for_freq, canonical_band, normalize_mode};
use crate::import::convert::Converted;
use crate::store::{Log, NewQso, Result, Source, StoreError, UploadStatus, SERVICES};
use sqlx::Row as _;

/// What the log table shows for one QSO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub start_utc: Option<i64>,
    pub call: Option<String>,
    pub band: Option<String>,
    pub freq_hz: Option<i64>,
    pub mode: Option<String>,
    pub submode: Option<String>,
    pub rst_sent: Option<String>,
    pub rst_rcvd: Option<String>,
    pub name: Option<String>,
    pub grid: Option<String>,
    pub state: Option<String>,
    pub country: Option<String>,
    pub park: Option<String>,
    pub comment: Option<String>,
}

const ROW_COLUMNS: &str = "id, start_utc, call, band, freq_hz, mode, submode, rst_sent, \
    rst_rcvd, name, grid, state, country, park, comment";

fn row_from(r: &sqlx::sqlite::SqliteRow) -> Row {
    Row {
        id: r.get(0),
        start_utc: r.get(1),
        call: r.get(2),
        band: r.get(3),
        freq_hz: r.get(4),
        mode: r.get(5),
        submode: r.get(6),
        rst_sent: r.get(7),
        rst_rcvd: r.get(8),
        name: r.get(9),
        grid: r.get(10),
        state: r.get(11),
        country: r.get(12),
        park: r.get(13),
        comment: r.get(14),
    }
}

/// Search and filters for the log table. Empty fields don't filter.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Matches call, name, comment, park or grid, anywhere, any case.
    pub text: Option<String>,
    pub band: Option<String>,
    /// Matches the mode or the submode, so `FT4` and `MFSK` both work.
    pub mode: Option<String>,
    /// Unix seconds, inclusive.
    pub from_utc: Option<i64>,
    /// Unix seconds, exclusive.
    pub to_utc: Option<i64>,
}

fn like_pattern(s: &str) -> String {
    let mut out = String::from("%");
    for ch in s.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

/// The part of a call that names the station: `W1AW` in `VE3/W1AW/P`.
pub fn base_call(call: &str) -> String {
    let c = call.trim().to_uppercase();
    c.split('/')
        .max_by_key(|p| {
            // Prefer the part with both letters and digits, then the longest.
            let has_digit = p.bytes().any(|b| b.is_ascii_digit());
            let has_alpha = p.bytes().any(|b| b.is_ascii_alphabetic());
            (has_digit && has_alpha && p.len() > 2, p.len())
        })
        .unwrap_or("")
        .to_string()
}

/// Earlier contacts with a station.
#[derive(Debug, Clone, Default)]
pub struct Earlier {
    pub total: usize,
    /// Newest first, at most the limit asked for.
    pub recent: Vec<Row>,
}

/// A contact typed in by hand.
#[derive(Debug, Clone, Default)]
pub struct Entry {
    pub station_call: String,
    pub call: String,
    pub start_utc: i64,
    pub end_utc: Option<i64>,
    pub band: Option<String>,
    pub freq_hz: Option<u64>,
    pub mode: String,
    pub submode: Option<String>,
    pub rst_sent: Option<String>,
    pub rst_rcvd: Option<String>,
    pub name: Option<String>,
    pub grid: Option<String>,
    pub comment: Option<String>,
    pub session_id: String,
}

fn clean(v: &Option<String>) -> Option<String> {
    v.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

impl Log {
    /// QSOs matching the filter, newest first.
    pub async fn query(&self, f: &Filter) -> Result<Vec<Row>> {
        let mut sql = format!(
            "SELECT {ROW_COLUMNS} FROM qso WHERE deleted = 0
             AND id NOT IN (SELECT old_id FROM qso_alias)"
        );
        if f.text.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            sql.push_str(
                " AND (call LIKE ?1 ESCAPE '\\' OR name LIKE ?1 ESCAPE '\\'
                   OR comment LIKE ?1 ESCAPE '\\' OR park LIKE ?1 ESCAPE '\\'
                   OR grid LIKE ?1 ESCAPE '\\')",
            );
        } else {
            sql.push_str(" AND ?1 IS NULL");
        }
        if f.band.as_deref().is_some_and(|s| !s.is_empty()) {
            sql.push_str(" AND band = ?2 COLLATE NOCASE");
        } else {
            sql.push_str(" AND ?2 IS NULL");
        }
        if f.mode.as_deref().is_some_and(|s| !s.is_empty()) {
            sql.push_str(" AND (mode = ?3 COLLATE NOCASE OR submode = ?3 COLLATE NOCASE)");
        } else {
            sql.push_str(" AND ?3 IS NULL");
        }
        if f.from_utc.is_some() {
            sql.push_str(" AND start_utc >= ?4");
        } else {
            sql.push_str(" AND ?4 IS NULL");
        }
        if f.to_utc.is_some() {
            sql.push_str(" AND start_utc < ?5");
        } else {
            sql.push_str(" AND ?5 IS NULL");
        }
        sql.push_str(" ORDER BY start_utc DESC, id DESC");

        // Bind in placeholder order; unused ones get NULL.
        let text = f
            .text
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(like_pattern);
        let band = f.band.clone().filter(|s| !s.is_empty());
        let mode = f.mode.clone().filter(|s| !s.is_empty());
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(text)
            .bind(band)
            .bind(mode)
            .bind(f.from_utc)
            .bind(f.to_utc)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.iter().map(row_from).collect())
    }

    /// Bands and modes in use, for the filter menus.
    pub async fn bands_and_modes(&self) -> Result<(Vec<String>, Vec<String>)> {
        let bands: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT band FROM qso WHERE band IS NOT NULL AND deleted = 0",
        )
        .fetch_all(self.pool())
        .await?;
        let modes: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT mode FROM qso WHERE mode IS NOT NULL AND deleted = 0
             UNION SELECT DISTINCT submode FROM qso WHERE submode IS NOT NULL AND deleted = 0",
        )
        .fetch_all(self.pool())
        .await?;
        // Bands in frequency order, then any unknown ones.
        let mut ordered: Vec<String> = crate::adif::enums::BANDS
            .iter()
            .map(|b| b.0.to_string())
            .filter(|b| bands.iter().any(|x| x.eq_ignore_ascii_case(b)))
            .collect();
        for b in bands {
            if !ordered.iter().any(|x| x.eq_ignore_ascii_case(&b)) {
                ordered.push(b);
            }
        }
        let mut modes = modes;
        modes.sort();
        modes.dedup();
        Ok((ordered, modes))
    }

    /// Earlier contacts with a station, matching portable and prefixed forms
    /// of the same call (`W1AW`, `W1AW/P`, `VE3/W1AW`).
    pub async fn earlier_contacts(&self, call: &str, limit: usize) -> Result<Earlier> {
        let base = base_call(call);
        if base.len() < 3 {
            return Ok(Earlier::default());
        }
        let sql = format!(
            "SELECT {ROW_COLUMNS} FROM qso WHERE deleted = 0
             AND id NOT IN (SELECT old_id FROM qso_alias)
             AND upper(call) LIKE ? ESCAPE '\\'
             ORDER BY start_utc DESC, id DESC"
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(like_pattern(&base))
            .fetch_all(self.pool())
            .await?;
        let matching: Vec<Row> = rows
            .iter()
            .map(row_from)
            .filter(|r| r.call.as_deref().is_some_and(|c| base_call(c) == base))
            .collect();
        Ok(Earlier {
            total: matching.len(),
            recent: matching.into_iter().take(limit).collect(),
        })
    }

    /// A stored setting.
    pub async fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(sqlx::query_scalar("SELECT value FROM meta WHERE key = ?")
            .bind(format!("setting.{key}"))
            .fetch_optional(self.pool())
            .await?)
    }

    /// Stores a setting.
    pub async fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO meta (key, value) VALUES (?, ?)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        )
        .bind(format!("setting.{key}"))
        .bind(value)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Logs a contact typed by hand. Returns its ID. Its uploads are pending.
    pub async fn log_entry(&self, e: &Entry) -> Result<String> {
        let call = e.call.trim().to_uppercase();
        if call.is_empty() {
            return Err(StoreError::Invalid("Type a call".into()));
        }
        let station = e.station_call.trim().to_uppercase();
        if station.is_empty() {
            return Err(StoreError::Invalid("Set your station call".into()));
        }
        let band = match (clean(&e.band), e.freq_hz) {
            (Some(b), f) => {
                let b = canonical_band(&b)
                    .ok_or_else(|| StoreError::Invalid(format!("{b} isn't a band")))?
                    .to_string();
                if let Some(fb) = f.and_then(band_for_freq) {
                    if fb != b {
                        return Err(StoreError::Invalid(format!(
                            "The frequency is in {fb}, not {b}"
                        )));
                    }
                }
                b
            }
            (None, Some(f)) => band_for_freq(f)
                .ok_or_else(|| StoreError::Invalid("The frequency isn't in a band".into()))?
                .to_string(),
            (None, None) => return Err(StoreError::Invalid("Choose a band".into())),
        };
        if e.mode.trim().is_empty() {
            return Err(StoreError::Invalid("Choose a mode".into()));
        }
        let m = normalize_mode(&e.mode, e.submode.as_deref());

        let mut c = Converted {
            station_call: Some(station.clone()),
            call: Some(call.clone()),
            start_utc: Some(e.start_utc),
            band: Some(band.clone()),
            mode: Some(m.mode.clone()),
            submode: m.submode.clone(),
            ..Default::default()
        };
        // Two contacts with one station in the same second get distinct IDs.
        let (known, _) = self.known_ids().await?;
        while known.contains(&c.id()) {
            c.repeat += 1;
        }
        let id = c.id();

        let mut values: Vec<(String, String)> = vec![
            ("station_call".into(), station),
            ("call".into(), call),
            ("start_utc".into(), e.start_utc.to_string()),
            ("band".into(), band),
            ("mode".into(), m.mode),
            ("session_id".into(), e.session_id.clone()),
        ];
        let mut add = |k: &str, v: Option<String>| {
            if let Some(v) = v {
                values.push((k.into(), v));
            }
        };
        add("end_utc", e.end_utc.map(|v| v.to_string()));
        add("freq_hz", e.freq_hz.map(|v| v.to_string()));
        add("submode", m.submode);
        add("rst_sent", clean(&e.rst_sent));
        add("rst_rcvd", clean(&e.rst_rcvd));
        add("name", clean(&e.name));
        add("grid", clean(&e.grid).map(|g| g.to_uppercase()));
        add("comment", clean(&e.comment));

        self.insert_new_qsos(
            &[NewQso {
                id: id.clone(),
                values,
                origin: None,
                uploads: SERVICES
                    .iter()
                    .map(|s| (*s, UploadStatus::Pending))
                    .collect(),
                held_for_review: false,
            }],
            Source::Operator,
            None,
            None,
        )
        .await?;
        self.queue_lookups(&[id.as_str()], false).await?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_calls() {
        assert_eq!(base_call("w1aw"), "W1AW");
        assert_eq!(base_call("W1AW/P"), "W1AW");
        assert_eq!(base_call("VE3/W1AW"), "W1AW");
        assert_eq!(base_call("W1AW/4"), "W1AW");
        assert_eq!(base_call("DL/K9ZZZ/MM"), "K9ZZZ");
    }

    #[test]
    fn like_escapes() {
        assert_eq!(like_pattern("50%_x"), "%50\\%\\_x%");
    }
}
