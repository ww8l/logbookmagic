//! Tauri layer for WW8L Logbook Magic. It only passes calls through to
//! `logbook-core`; no log rules belong here.

#[tauri::command]
fn core_version() -> String {
    logbook_core::version().to_string()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![core_version])
        .run(tauri::generate_context!())
        .expect("error while running WW8L Logbook Magic");
}
