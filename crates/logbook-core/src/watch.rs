//! Watched folders: ADIF files in them are imported as they appear and grow.
//!
//! Each file's read position is remembered, so a growing log (WSJT-X keeps
//! adding to `wsjtx_log.adi`) brings in only its new records. A record is
//! imported only once its `<EOR>` is there. If a file shrinks or its start
//! changes, it is read again from the top; IDs make that harmless.
//!
//! Files are only ever opened for reading.

use crate::adif;
use crate::import::{self, ImportOptions};
use crate::store::{Log, Result, StoreError};
use sqlx::Row;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// A folder being watched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub id: String,
    pub path: String,
    /// New QSOs from this folder become `pending` (true) or `held` (false).
    pub upload: bool,
    /// For records with no `STATION_CALLSIGN` or `OPERATOR`.
    pub station_call: String,
    pub added_at: i64,
    /// When the folder was last looked at (seconds since 1970, UTC).
    pub checked_at: Option<i64>,
    /// Why the folder couldn't be read last time, if it couldn't.
    pub error: Option<String>,
}

/// How far one file has been read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchedFile {
    pub path: String,
    pub position: i64,
    pub size: i64,
    pub read_at: i64,
    /// QSOs this file has added to the log, in total.
    pub added: i64,
    /// Of those, how many went to the review list.
    pub reviews: i64,
    /// The file ends partway through a record, which waits for its `<EOR>`.
    pub waiting: bool,
    pub error: Option<String>,
}

/// What reading one file did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileRead {
    pub path: String,
    pub added: usize,
    pub duplicates: usize,
    pub merged: usize,
    pub reviews: usize,
    /// The file had shrunk or been replaced, so it was read from the top.
    pub restarted: bool,
    pub waiting: bool,
    pub error: Option<String>,
}

/// The ADIF files directly inside `dir` (`.adi` or `.adif`, any case),
/// sorted. Hidden files, such as macOS `._` copies, are skipped.
pub fn adif_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with('.') {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        if !matches!(ext.as_deref(), Some("adi" | "adif")) {
            continue;
        }
        // Follows links, so a linked file counts too.
        if std::fs::metadata(&path)
            .map(|m| m.is_file())
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// FNV-1a, 64 bits: a stable checksum of a file's start.
fn checksum(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}-{}", bytes.len())
}

fn now_s() -> i64 {
    crate::store::now_ms() / 1000
}

fn folder_from_row(r: &sqlx::sqlite::SqliteRow) -> Folder {
    Folder {
        id: r.get("id"),
        path: r.get("path"),
        upload: r.get::<i64, _>("upload") != 0,
        station_call: r.get("station_call"),
        added_at: r.get("added_at"),
        checked_at: r.get("checked_at"),
        error: r.get("error"),
    }
}

fn clean_call(call: &str) -> Result<String> {
    let c = call.trim().to_uppercase();
    if c.is_empty() {
        return Err(StoreError::Invalid(
            "A watched folder needs a station call for records that have none".into(),
        ));
    }
    Ok(c)
}

impl Log {
    /// Starts watching a folder. Files already in it are read on the next
    /// check, like files dropped in later.
    pub async fn add_watch_folder(
        &self,
        path: &str,
        upload: bool,
        station_call: &str,
    ) -> Result<Folder> {
        let call = clean_call(station_call)?;
        if !Path::new(path).is_dir() {
            return Err(StoreError::Invalid(format!("{path} is not a folder")));
        }
        let taken: Option<String> =
            sqlx::query_scalar("SELECT id FROM watch_folder WHERE path = ?")
                .bind(path)
                .fetch_optional(self.pool())
                .await?;
        if taken.is_some() {
            return Err(StoreError::Invalid(format!(
                "{path} is already being watched"
            )));
        }
        let f = Folder {
            id: uuid::Uuid::new_v4().to_string(),
            path: path.to_string(),
            upload,
            station_call: call,
            added_at: now_s(),
            checked_at: None,
            error: None,
        };
        sqlx::query(
            "INSERT INTO watch_folder (id, path, upload, station_call, added_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&f.id)
        .bind(&f.path)
        .bind(i64::from(f.upload))
        .bind(&f.station_call)
        .bind(f.added_at)
        .execute(self.pool())
        .await?;
        Ok(f)
    }

    /// Changes a folder's settings. They apply to records read from now on.
    pub async fn set_watch_folder(&self, id: &str, upload: bool, station_call: &str) -> Result<()> {
        let call = clean_call(station_call)?;
        let done = sqlx::query("UPDATE watch_folder SET upload = ?, station_call = ? WHERE id = ?")
            .bind(i64::from(upload))
            .bind(call)
            .bind(id)
            .execute(self.pool())
            .await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::NotFound(format!("watched folder {id}")));
        }
        Ok(())
    }

    /// Stops watching a folder. QSOs already imported from it stay.
    pub async fn remove_watch_folder(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM watch_folder WHERE id = ?")
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Every watched folder, in the order they were added.
    pub async fn watch_folders(&self) -> Result<Vec<Folder>> {
        let rows = sqlx::query("SELECT * FROM watch_folder ORDER BY added_at, path")
            .fetch_all(self.pool())
            .await?;
        Ok(rows.iter().map(folder_from_row).collect())
    }

    /// The files read from a folder so far.
    pub async fn watch_files(&self, folder_id: &str) -> Result<Vec<WatchedFile>> {
        let rows = sqlx::query("SELECT * FROM watch_file WHERE folder_id = ? ORDER BY path")
            .bind(folder_id)
            .fetch_all(self.pool())
            .await?;
        Ok(rows
            .iter()
            .map(|r| WatchedFile {
                path: r.get("path"),
                position: r.get("position"),
                size: r.get("size"),
                read_at: r.get("read_at"),
                added: r.get("added"),
                reviews: r.get("reviews"),
                waiting: r.get::<i64, _>("waiting") != 0,
                error: r.get("error"),
            })
            .collect())
    }

    async fn folder_checked(&self, id: &str, error: Option<&str>) -> Result<()> {
        sqlx::query("UPDATE watch_folder SET checked_at = ?, error = ? WHERE id = ?")
            .bind(now_s())
            .bind(error)
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }
}

/// Where a file was left last time.
struct Saved {
    position: usize,
    prefix_hash: String,
    size: i64,
    modified_ms: Option<i64>,
    error: Option<String>,
}

async fn saved(log: &Log, folder_id: &str, path: &str) -> Result<Option<Saved>> {
    let row = sqlx::query(
        "SELECT position, prefix_hash, size, modified_ms, error FROM watch_file
         WHERE folder_id = ? AND path = ?",
    )
    .bind(folder_id)
    .bind(path)
    .fetch_optional(log.pool())
    .await?;
    Ok(row.map(|r| Saved {
        position: r.get::<i64, _>("position").max(0) as usize,
        prefix_hash: r.get("prefix_hash"),
        size: r.get("size"),
        modified_ms: r.get("modified_ms"),
        error: r.get("error"),
    }))
}

#[allow(clippy::too_many_arguments)]
async fn save(
    log: &Log,
    folder_id: &str,
    path: &str,
    position: usize,
    prefix_hash: &str,
    size: usize,
    modified_ms: Option<i64>,
    read: &FileRead,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO watch_file (folder_id, path, position, prefix_hash, size, modified_ms,
           read_at, added, reviews, waiting, error)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (folder_id, path) DO UPDATE SET
           position = ?3, prefix_hash = ?4, size = ?5, modified_ms = ?6, read_at = ?7,
           added = added + ?8, reviews = reviews + ?9, waiting = ?10, error = ?11",
    )
    .bind(folder_id)
    .bind(path)
    .bind(position as i64)
    .bind(prefix_hash)
    .bind(size as i64)
    .bind(modified_ms)
    .bind(now_s())
    .bind(read.added as i64)
    .bind(read.reviews as i64)
    .bind(i64::from(read.waiting))
    .bind(read.error.as_deref())
    .execute(log.pool())
    .await?;
    Ok(())
}

/// Reads a whole file without ever opening it for writing.
fn read_only(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut f = File::open(path)?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Reads one file of a watched folder and imports any records added since
/// last time. Returns `None` if the file hasn't changed.
pub async fn check_file(log: &Log, folder: &Folder, path: &Path) -> Result<Option<FileRead>> {
    let key = path.to_string_lossy().into_owned();
    let mut read = FileRead {
        path: key.clone(),
        ..Default::default()
    };
    let before = saved(log, &folder.id, &key).await?;

    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) => {
            read.error = Some(format!("Can't read the file: {e}"));
            return Ok(Some(read));
        }
    };
    let modified_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64);
    if let Some(s) = &before {
        if s.error.is_none() && s.size == meta.len() as i64 && s.modified_ms == modified_ms {
            return Ok(None);
        }
    }

    let bytes = match read_only(path) {
        Ok(b) => b,
        Err(e) => {
            read.error = Some(format!("Can't read the file: {e}"));
            let (pos, hash) = before
                .as_ref()
                .map(|s| (s.position, s.prefix_hash.clone()))
                .unwrap_or((0, checksum(&[])));
            save(log, &folder.id, &key, pos, &hash, 0, None, &read).await?;
            return Ok(Some(read));
        }
    };

    // Pick up where we left off, unless the file shrank or its start changed.
    let mut from = 0;
    if let Some(s) = &before {
        if s.position <= bytes.len() && checksum(&bytes[..s.position]) == s.prefix_hash {
            from = s.position;
        } else {
            read.restarted = true;
        }
    }

    let file = adif::parse(&bytes);
    read.waiting = file.unfinished.is_some();
    let mut to = from.max(file.complete_until.min(bytes.len()));
    if file.records.iter().any(|r| r.span.end > from) {
        let opts = ImportOptions {
            upload: folder.upload,
            station_call: Some(folder.station_call.clone()),
            source_file: Some(key.clone()),
            resume_from: from,
        };
        match import::import_parsed(log, &bytes, &file, &opts).await {
            Ok(r) => {
                read.added = r.added;
                read.duplicates = r.duplicates;
                read.merged = r.merged;
                read.reviews = r.reviews;
            }
            Err(e) => {
                // Leave the position where it was, and try again next time.
                read.error = Some(e.to_string());
                to = from;
            }
        }
    }
    save(
        log,
        &folder.id,
        &key,
        to,
        &checksum(&bytes[..to]),
        bytes.len(),
        modified_ms,
        &read,
    )
    .await?;
    Ok(Some(read))
}

/// Looks at every file in a folder and imports what is new. Only files that
/// changed are listed.
pub async fn check_folder(log: &Log, folder: &Folder) -> Result<Vec<FileRead>> {
    let files = match adif_files(Path::new(&folder.path)) {
        Ok(f) => f,
        Err(e) => {
            let msg = format!("Can't open the folder: {e}");
            log.folder_checked(&folder.id, Some(&msg)).await?;
            return Ok(Vec::new());
        }
    };
    let mut out = Vec::new();
    for path in files {
        if let Some(r) = check_file(log, folder, &path).await? {
            out.push(r);
        }
    }
    log.folder_checked(&folder.id, None).await?;
    Ok(out)
}

/// Checks every watched folder.
pub async fn check_all(log: &Log) -> Result<Vec<FileRead>> {
    let mut out = Vec::new();
    for f in log.watch_folders().await? {
        out.extend(check_folder(log, &f).await?);
    }
    Ok(out)
}
