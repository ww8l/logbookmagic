//! Tauri layer for WW8L Logbook Magic. It only passes calls through to
//! `logbook-core`; no log rules belong here.

use logbook_core::adif;
use logbook_core::import::{self, ImportOptions};
use logbook_core::logging::{Entry, Filter, Row};
use logbook_core::store::{Log, Qso, ReviewAction, SERVICES};
use logbook_core::watch;
use logbook_core::{export, lossless};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use tauri::{Emitter, Manager};

mod lookups;

struct AppState {
    log: Log,
    /// The session for contacts typed while the app is open.
    session_id: String,
    lookups: lookups::Lookups,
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
        ..Default::default()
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
        ..Default::default()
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
async fn export_count(
    state: tauri::State<'_, AppState>,
    from_utc: Option<i64>,
    to_utc: Option<i64>,
) -> CmdResult<i64> {
    state.log.count_between(from_utc, to_utc).await.map_err(err)
}

/// Writes the log, or the part of it between two times, to `path`.
#[tauri::command]
async fn export_log(
    state: tauri::State<'_, AppState>,
    path: String,
    from_utc: Option<i64>,
    to_utc: Option<i64>,
) -> CmdResult<usize> {
    let (text, count) = export::export_between(&state.log, from_utc, to_utc)
        .await
        .map_err(err)?;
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

/// One table row: id, start, call, band, freq_hz, mode, submode, rst_sent,
/// rst_rcvd, name, grid, state, country, park, comment. Sent as an array to
/// keep a large log small on the way to the screen.
type RowTuple = (
    String,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn tuple(r: Row) -> RowTuple {
    (
        r.id,
        r.start_utc,
        r.call,
        r.band,
        r.freq_hz,
        r.mode,
        r.submode,
        r.rst_sent,
        r.rst_rcvd,
        r.name,
        r.grid,
        r.state,
        r.country,
        r.park,
        r.comment,
    )
}

#[derive(Deserialize)]
struct FilterArgs {
    text: Option<String>,
    band: Option<String>,
    mode: Option<String>,
    from_utc: Option<i64>,
    to_utc: Option<i64>,
}

#[tauri::command]
async fn query_log(
    state: tauri::State<'_, AppState>,
    filter: FilterArgs,
) -> CmdResult<Vec<RowTuple>> {
    let f = Filter {
        text: filter.text,
        band: filter.band,
        mode: filter.mode,
        from_utc: filter.from_utc,
        to_utc: filter.to_utc,
    };
    Ok(state
        .log
        .query(&f)
        .await
        .map_err(err)?
        .into_iter()
        .map(tuple)
        .collect())
}

#[tauri::command]
async fn bands_and_modes(
    state: tauri::State<'_, AppState>,
) -> CmdResult<(Vec<String>, Vec<String>)> {
    state.log.bands_and_modes().await.map_err(err)
}

#[derive(Serialize)]
struct EarlierView {
    total: usize,
    recent: Vec<RowTuple>,
}

#[tauri::command]
async fn earlier_contacts(
    state: tauri::State<'_, AppState>,
    call: String,
) -> CmdResult<EarlierView> {
    let e = state.log.earlier_contacts(&call, 12).await.map_err(err)?;
    Ok(EarlierView {
        total: e.total,
        recent: e.recent.into_iter().map(tuple).collect(),
    })
}

#[tauri::command]
async fn get_setting(state: tauri::State<'_, AppState>, key: String) -> CmdResult<Option<String>> {
    state.log.setting(&key).await.map_err(err)
}

#[tauri::command]
async fn set_setting(
    state: tauri::State<'_, AppState>,
    key: String,
    value: String,
) -> CmdResult<()> {
    state.log.set_setting(&key, &value).await.map_err(err)
}

#[derive(Deserialize)]
struct EntryArgs {
    station_call: String,
    call: String,
    start_utc: i64,
    end_utc: Option<i64>,
    band: Option<String>,
    /// Frequency in MHz as typed. Converted with decimal arithmetic.
    freq_mhz: Option<String>,
    mode: String,
    rst_sent: Option<String>,
    rst_rcvd: Option<String>,
    name: Option<String>,
    grid: Option<String>,
    comment: Option<String>,
}

fn freq_hz(mhz: Option<&str>) -> CmdResult<Option<u64>> {
    match mhz.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(t) => adif::parse_freq_mhz(t)
            .map(|f| Some(f.hz))
            .ok_or_else(|| format!("{t} isn't a frequency in MHz")),
    }
}

#[tauri::command]
async fn log_qso(state: tauri::State<'_, AppState>, entry: EntryArgs) -> CmdResult<String> {
    let e = Entry {
        station_call: entry.station_call,
        call: entry.call,
        start_utc: entry.start_utc,
        end_utc: entry.end_utc,
        band: entry.band,
        freq_hz: freq_hz(entry.freq_mhz.as_deref())?,
        mode: entry.mode,
        submode: None,
        rst_sent: entry.rst_sent,
        rst_rcvd: entry.rst_rcvd,
        name: entry.name,
        grid: entry.grid,
        comment: entry.comment,
        session_id: state.session_id.clone(),
    };
    state.log.log_entry(&e).await.map_err(err)
}

#[derive(Serialize)]
struct HistoryItem {
    field: String,
    value: Option<String>,
    source: &'static str,
    time_ms: i64,
    this_device: bool,
}

#[derive(Serialize)]
struct QsoDetail {
    id: String,
    deleted: bool,
    /// Field keys (columns such as `call`, extras such as `APP_X`) and values.
    fields: BTreeMap<String, String>,
    history: Vec<HistoryItem>,
    /// Original records as received, as text.
    origins: Vec<String>,
}

#[tauri::command]
async fn qso_detail(state: tauri::State<'_, AppState>, id: String) -> CmdResult<QsoDetail> {
    let log = &state.log;
    let q = log
        .get_qso(&id)
        .await
        .map_err(err)?
        .ok_or_else(|| format!("No QSO {id}"))?;
    let me = log.device_id().to_string();
    let history = log
        .history(&id)
        .await
        .map_err(err)?
        .into_iter()
        .map(|c| HistoryItem {
            this_device: c.device_id == me,
            field: c.field,
            value: c.value,
            source: c.source.as_str(),
            time_ms: c.time_ms,
        })
        .collect();
    let origins = log
        .origins(&id)
        .await
        .map_err(err)?
        .into_iter()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .collect();
    Ok(QsoDetail {
        id: q.id,
        deleted: q.deleted,
        fields: q.fields,
        history,
        origins,
    })
}

/// Sets or clears one field by hand. `freq_mhz` is accepted as a key and
/// stored as `freq_hz`.
#[tauri::command]
async fn edit_field(
    state: tauri::State<'_, AppState>,
    id: String,
    key: String,
    value: Option<String>,
) -> CmdResult<()> {
    let value = value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let (key, value) = if key == "freq_mhz" {
        (
            "freq_hz".to_string(),
            freq_hz(value.as_deref())?.map(|h| h.to_string()),
        )
    } else {
        (key, value)
    };
    state
        .log
        .set_field(&id, &key, value.as_deref())
        .await
        .map_err(err)
}

#[tauri::command]
async fn delete_qso(state: tauri::State<'_, AppState>, id: String) -> CmdResult<()> {
    state.log.delete_qso(&id).await.map_err(err)
}

#[tauri::command]
async fn restore_qso(state: tauri::State<'_, AppState>, id: String) -> CmdResult<()> {
    state.log.restore_qso(&id).await.map_err(err)
}

#[derive(Serialize)]
struct WatchedFileView {
    name: String,
    path: String,
    added: i64,
    reviews: i64,
    waiting: bool,
    read_at: i64,
    error: Option<String>,
}

#[derive(Serialize)]
struct FolderView {
    id: String,
    path: String,
    upload: bool,
    station_call: String,
    checked_at: Option<i64>,
    error: Option<String>,
    files: Vec<WatchedFileView>,
}

#[tauri::command]
async fn list_watch_folders(state: tauri::State<'_, AppState>) -> CmdResult<Vec<FolderView>> {
    let log = &state.log;
    let mut out = Vec::new();
    for f in log.watch_folders().await.map_err(err)? {
        let files = log
            .watch_files(&f.id)
            .await
            .map_err(err)?
            .into_iter()
            .map(|w| WatchedFileView {
                name: std::path::Path::new(&w.path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| w.path.clone()),
                path: w.path,
                added: w.added,
                reviews: w.reviews,
                waiting: w.waiting,
                read_at: w.read_at,
                error: w.error,
            })
            .collect();
        out.push(FolderView {
            id: f.id,
            path: f.path,
            upload: f.upload,
            station_call: f.station_call,
            checked_at: f.checked_at,
            error: f.error,
            files,
        });
    }
    Ok(out)
}

#[tauri::command]
async fn add_watch_folder(
    state: tauri::State<'_, AppState>,
    path: String,
    upload: bool,
    station_call: String,
) -> CmdResult<()> {
    state
        .log
        .add_watch_folder(&path, upload, &station_call)
        .await
        .map(|_| ())
        .map_err(err)
}

#[tauri::command]
async fn set_watch_folder(
    state: tauri::State<'_, AppState>,
    id: String,
    upload: bool,
    station_call: String,
) -> CmdResult<()> {
    state
        .log
        .set_watch_folder(&id, upload, &station_call)
        .await
        .map_err(err)
}

#[tauri::command]
async fn remove_watch_folder(state: tauri::State<'_, AppState>, id: String) -> CmdResult<()> {
    state.log.remove_watch_folder(&id).await.map_err(err)
}

#[derive(Serialize, Clone)]
struct WatchNews {
    added: usize,
    reviews: usize,
    files: Vec<String>,
    errors: Vec<String>,
}

/// Looks at the watched folders every two seconds, and tells the screens
/// when something was imported.
async fn watch_loop(app: tauri::AppHandle) {
    let mut last_errors: Vec<String> = Vec::new();
    loop {
        let state = app.state::<AppState>();
        match watch::check_all(&state.log).await {
            Ok(reads) => {
                let errors: Vec<String> = reads
                    .iter()
                    .filter_map(|r| r.error.as_ref().map(|e| format!("{}: {e}", r.path)))
                    .collect();
                let added: usize = reads.iter().map(|r| r.added).sum();
                let changed = reads.iter().any(|r| r.added + r.merged + r.duplicates > 0);
                if changed || errors != last_errors {
                    let news = WatchNews {
                        added,
                        reviews: reads.iter().map(|r| r.reviews).sum(),
                        files: reads
                            .iter()
                            .filter(|r| r.added > 0)
                            .map(|r| {
                                std::path::Path::new(&r.path)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default()
                            })
                            .collect(),
                        errors: errors.clone(),
                    };
                    let _ = app.emit("watch-news", news);
                    last_errors = errors;
                }
            }
            Err(e) => eprintln!("watched folders: {e}"),
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}

/// The log file. `LOGBOOKMAGIC_DB` points the app at another file, for
/// trying things without touching the real log.
fn log_path(app: &tauri::AppHandle) -> Result<PathBuf, Box<dyn std::error::Error>> {
    if let Some(p) = std::env::var_os("LOGBOOKMAGIC_DB") {
        return Ok(PathBuf::from(p));
    }
    let dir = app.path().app_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("logbook.sqlite"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // So a development build can't be mistaken for the installed app.
            if cfg!(debug_assertions) {
                for window in app.webview_windows().values() {
                    window.set_title("WW8L Logbook Magic (DEV)")?;
                }
            }
            let path = log_path(app.handle())?;
            let (log, session_id) = tauri::async_runtime::block_on(async {
                let log = Log::open(&path).await?;
                let session = log
                    .new_session(
                        None,
                        Some(&format!("Logbook Magic {}", logbook_core::version())),
                    )
                    .await?;
                Ok::<_, logbook_core::store::StoreError>((log, session))
            })?;
            app.manage(AppState {
                log,
                session_id,
                lookups: lookups::Lookups::new(),
            });
            tauri::async_runtime::spawn(lookups::run(app.handle().clone()));
            tauri::async_runtime::spawn(watch_loop(app.handle().clone()));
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
            query_log,
            bands_and_modes,
            earlier_contacts,
            get_setting,
            set_setting,
            log_qso,
            qso_detail,
            edit_field,
            delete_qso,
            restore_qso,
            list_watch_folders,
            add_watch_folder,
            set_watch_folder,
            remove_watch_folder,
            export_count,
            export_log,
            lossless_check,
            lookups::lookup_status,
            lookups::lookup_sign_in,
            lookups::lookup_sign_out,
            lookups::queue_lookups,
            lookups::lookup_typed,
        ])
        .run(tauri::generate_context!())
        .expect("error while running WW8L Logbook Magic");
}
