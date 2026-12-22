//! Tauri layer for WW8L Logbook Magic. It only passes calls through to
//! `logbook-core`; no log rules belong here.

use logbook_core::adif;
use logbook_core::import::{self, ImportOptions};
use logbook_core::store::{Log, Qso, ReviewAction, SERVICES};
use logbook_core::{export, lossless};
use serde::Serialize;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use tauri::Manager;

struct AppState {
    log: Log,
}

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Reads a file the user chose. Source files are only ever read.
fn read_file(path: &str) -> CmdResult<Vec<u8>> {
    std::fs::read(path).map_err(|e| format!("Can't read {path}: {e}"))
}

/// A quick fingerprint, so an import saves exactly the file that was previewed.
fn fingerprint(bytes: &[u8]) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    format!("{:x}-{}", h.finish(), bytes.len())
}

#[tauri::command]
fn core_version() -> String {
    logbook_core::version().to_string()
}

#[derive(Serialize)]
struct LogSummary {
    qsos: i64,
    open_reviews: usize,
    path: String,
}

#[tauri::command]
async fn log_summary(state: tauri::State<'_, AppState>) -> CmdResult<LogSummary> {
    let log = &state.log;
    Ok(LogSummary {
        qsos: log.qso_count().await.map_err(err)?,
        open_reviews: log.open_reviews().await.map_err(err)?.len(),
        path: log
            .path()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
    })
}

#[derive(Serialize)]
struct ServiceCount {
    service: &'static str,
    would_upload: usize,
    already_sent: usize,
}

#[derive(Serialize)]
struct Problem {
    record: Option<usize>,
    message: String,
}

#[derive(Serialize)]
struct Preview {
    fingerprint: String,
    records: usize,
    new: usize,
    duplicates: usize,
    merges: usize,
    reviews: usize,
    missing_station_call: usize,
    services: Vec<ServiceCount>,
    problems: Vec<Problem>,
    problem_count: usize,
    unfinished_record: bool,
    program: Option<String>,
    windows_1252: bool,
}

#[tauri::command]
async fn preview_import(
    state: tauri::State<'_, AppState>,
    path: String,
    station_call: Option<String>,
) -> CmdResult<Preview> {
    let bytes = read_file(&path)?;
    let file = adif::parse(&bytes);
    let opts = ImportOptions {
        upload: false,
        station_call,
        source_file: Some(path),
    };
    let p = import::plan(&state.log, &file, &opts).await.map_err(err)?;
    Ok(Preview {
        fingerprint: fingerprint(&bytes),
        records: p.records,
        new: p.new,
        duplicates: p.duplicates,
        merges: p.merges,
        reviews: p.reviews,
        missing_station_call: p.missing_station_call,
        services: SERVICES
            .iter()
            .map(|s| ServiceCount {
                service: s.label(),
                would_upload: p
                    .uploads_if_checked
                    .iter()
                    .find(|x| x.0 == *s)
                    .map_or(0, |x| x.1),
                already_sent: p.already_sent.iter().find(|x| x.0 == *s).map_or(0, |x| x.1),
            })
            .collect(),
        problem_count: p.problems.len(),
        problems: p
            .problems
            .iter()
            .take(300)
            .map(|(r, m)| Problem {
                record: *r,
                message: m.clone(),
            })
            .collect(),
        unfinished_record: p.unfinished_record,
        program: p.program,
        windows_1252: p.encoding == Some(adif::Encoding::Windows1252),
    })
}

#[derive(Serialize)]
struct ImportDone {
    added: usize,
    duplicates: usize,
    merged: usize,
    reviews: usize,
    fields_filled: usize,
}

#[tauri::command]
async fn run_import(
    state: tauri::State<'_, AppState>,
    path: String,
    upload: bool,
    station_call: Option<String>,
    fingerprint_seen: String,
) -> CmdResult<ImportDone> {
    let bytes = read_file(&path)?;
    if fingerprint(&bytes) != fingerprint_seen {
        return Err("The file changed since the preview. Preview it again.".into());
    }
    let opts = ImportOptions {
        upload,
        station_call,
        source_file: Some(path),
    };
    let r = import::import(&state.log, &bytes, &opts)
        .await
        .map_err(err)?;
    Ok(ImportDone {
        added: r.added,
        duplicates: r.duplicates,
        merged: r.merged,
        reviews: r.reviews,
        fields_filled: r.fields_filled,
    })
}

#[derive(Serialize)]
struct QsoView {
    id: String,
    /// ADIF field names and values, as export would write them.
    fields: BTreeMap<String, String>,
}

fn view(q: &Qso) -> QsoView {
    QsoView {
        id: q.id.clone(),
        fields: export::qso_to_fields(q)
            .into_iter()
            .filter(|f| f.name != import::convert::ID_FIELD)
            .map(|f| (f.name, f.value))
            .collect(),
    }
}

#[derive(Serialize)]
struct ReviewView {
    id: i64,
    reason: String,
    seconds_apart: Option<i64>,
    imported: Option<QsoView>,
    other: Option<QsoView>,
}

#[tauri::command]
async fn list_reviews(state: tauri::State<'_, AppState>) -> CmdResult<Vec<ReviewView>> {
    let log = &state.log;
    let mut out = Vec::new();
    for r in log.open_reviews().await.map_err(err)? {
        let a = log.resolve_id(&r.qso_id).await.map_err(err)?;
        let b = log.resolve_id(&r.other_id).await.map_err(err)?;
        out.push(ReviewView {
            id: r.id,
            reason: r.reason,
            seconds_apart: r.seconds_apart,
            imported: log.get_qso(&a).await.map_err(err)?.as_ref().map(view),
            other: log.get_qso(&b).await.map_err(err)?.as_ref().map(view),
        });
    }
    Ok(out)
}

#[tauri::command]
async fn resolve_review(state: tauri::State<'_, AppState>, id: i64, merge: bool) -> CmdResult<()> {
    let action = if merge {
        ReviewAction::Merge
    } else {
        ReviewAction::KeepBoth
    };
    state
        .log
        .resolve_review(id, action)
        .await
        .map(|_| ())
        .map_err(err)
}

#[tauri::command]
async fn keep_all_reviews(state: tauri::State<'_, AppState>) -> CmdResult<usize> {
    state
        .log
        .resolve_all_reviews(ReviewAction::KeepBoth)
        .await
        .map_err(err)
}

#[tauri::command]
async fn export_log(state: tauri::State<'_, AppState>, path: String) -> CmdResult<i64> {
    let text = export::export_log(&state.log).await.map_err(err)?;
    let count = state.log.qso_count().await.map_err(err)?;
    // Write beside the target first, then move into place, so a failed
    // write never leaves half a file.
    let tmp = format!("{path}.part");
    std::fs::write(&tmp, text).map_err(|e| format!("Can't write {path}: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("Can't write {path}: {e}"))?;
    Ok(count)
}

#[derive(Serialize)]
struct CheckResult {
    passed: bool,
    report: String,
}

#[tauri::command]
async fn lossless_check(path: String) -> CmdResult<CheckResult> {
    let bytes = read_file(&path)?;
    // Runs entirely in memory: the real log is never touched.
    let r = lossless::check(&bytes).await.map_err(err)?;
    Ok(CheckResult {
        passed: r.passed(),
        report: format!("File: {path}\n\n{}", r.to_text()),
    })
}

fn log_path(app: &tauri::AppHandle) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let dir = app.path().app_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("logbook.sqlite"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let path = log_path(app.handle())?;
            let log = tauri::async_runtime::block_on(Log::open(&path))?;
            app.manage(AppState { log });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            core_version,
            log_summary,
            preview_import,
            run_import,
            list_reviews,
            resolve_review,
            keep_all_reviews,
            export_log,
            lossless_check,
        ])
        .run(tauri::generate_context!())
        .expect("error while running WW8L Logbook Magic");
}
