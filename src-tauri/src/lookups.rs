//! Runs call lookups in the background, and keeps the QRZ password in the
//! operating system's secure storage. The rules are in `logbook_core::lookup`.

use crate::{err, AppState, CmdResult};
use logbook_core::lookup::qrz::{self, Account, Credentials};
use logbook_core::lookup::{self, LookupError, Worker};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

/// The username is a setting in the log; the password never is.
const USERNAME: &str = "qrz_username";
/// Screens reload at most this often while a long queue is worked through.
const NEWS_EVERY: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Shown {
    account: Account,
    error: Option<String>,
}

pub struct Lookups {
    worker: tokio::sync::Mutex<Worker>,
    /// Kept apart from the worker, so the screen never waits for a request.
    shown: Mutex<Shown>,
    /// The sign-in changed.
    wake: tokio::sync::Notify,
    /// Counts lookups for the entry line, so only the latest one is sent.
    typed: AtomicU64,
}

fn service_url() -> String {
    // Development builds can use a stand-in. Released ones only ever send the
    // password to QRZ.
    #[cfg(debug_assertions)]
    if let Ok(u) = std::env::var("LOGBOOKMAGIC_QRZ_URL") {
        return u;
    }
    qrz::URL.to_string()
}

impl Lookups {
    pub fn new() -> Lookups {
        Lookups {
            worker: tokio::sync::Mutex::new(Worker::new(&service_url())),
            shown: Mutex::default(),
            wake: tokio::sync::Notify::new(),
            typed: AtomicU64::new(0),
        }
    }

    fn show(&self, account: &Account, error: Option<String>) {
        *self.shown.lock().expect("never poisoned") = Shown {
            account: account.clone(),
            error,
        };
    }
}

/// Uses the keychain off the main thread, because it may ask the user first.
async fn keychain<T: Send + 'static>(
    username: String,
    f: impl FnOnce(keyring::Entry) -> keyring::Result<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(move || {
        keyring::Entry::new("com.ww8l.logbookmagic.qrz", &username).and_then(f)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

async fn saved_username(state: &AppState) -> CmdResult<Option<String>> {
    let name = state.log.setting(USERNAME).await.map_err(err)?;
    Ok(name.filter(|n| !n.is_empty()))
}

/// Reads the saved password, once a lookup needs it. The system may ask the
/// user first, so if they say no they aren't asked again until they sign in.
async fn unlock(state: &AppState, w: &mut Worker) {
    let Ok(Some(username)) = saved_username(state).await else {
        w.sign_out();
        return;
    };
    match keychain(username.clone(), |e| e.get_password()).await {
        Ok(password) => w.resume(Credentials { username, password }),
        Err(e) => {
            w.sign_out();
            state.lookups.show(
                w.account(),
                Some(format!(
                    "Can't read the saved password ({e}). Sign in again."
                )),
            );
        }
    }
}

pub async fn run(app: tauri::AppHandle) {
    let state = app.state::<AppState>();
    let l = &state.lookups;
    if let Ok(Some(_)) = saved_username(&state).await {
        l.worker.lock().await.resume_locked();
    }

    let mut unseen = false;
    let mut last_news: Option<Instant> = None;
    loop {
        let wait = {
            let mut w = l.worker.lock().await;
            match w.step(&state.log).await {
                Ok(s) if s.error == Some(LookupError::Locked) => {
                    unlock(&state, &mut w).await;
                    Some(Duration::ZERO)
                }
                Ok(s) => {
                    unseen |= s.filled > 0;
                    // Signed out, whatever is shown stays.
                    if s.wait.is_some() || s.error.is_some() {
                        l.show(w.account(), s.error.map(|e| e.to_string()));
                    }
                    s.wait
                }
                Err(e) => {
                    eprintln!("lookups: {e}");
                    Some(Duration::from_secs(10))
                }
            }
        };
        if unseen && last_news.is_none_or(|t| t.elapsed() >= NEWS_EVERY) {
            let _ = app.emit("log-changed", ());
            unseen = false;
            last_news = Some(Instant::now());
        }
        match wait {
            Some(d) => tokio::select! {
                _ = tokio::time::sleep(d) => {}
                _ = l.wake.notified() => {}
            },
            None => l.wake.notified().await,
        }
    }
}

#[derive(Serialize)]
pub struct LookupStatus {
    signed_in_as: Option<String>,
    subscribed_until: Option<String>,
    lookups_today: Option<String>,
    message: Option<String>,
    error: Option<String>,
    waiting: i64,
}

#[tauri::command]
pub async fn lookup_status(state: tauri::State<'_, AppState>) -> CmdResult<LookupStatus> {
    let signed_in_as = saved_username(&state).await?;
    let waiting = state.log.lookups_waiting().await.map_err(err)?;
    let shown = state.lookups.shown.lock().expect("never poisoned");
    Ok(LookupStatus {
        signed_in_as,
        subscribed_until: shown.account.subscribed_until.clone(),
        lookups_today: shown.account.lookups_today.clone(),
        message: shown.account.message.clone(),
        error: shown.error.clone(),
        waiting,
    })
}

#[tauri::command]
pub async fn lookup_sign_in(
    state: tauri::State<'_, AppState>,
    username: String,
    password: String,
) -> CmdResult<()> {
    let username = username.trim().to_string();
    if username.is_empty() || password.is_empty() {
        return Err("Type your QRZ username and password".into());
    }
    let l = &state.lookups;
    {
        let mut w = l.worker.lock().await;
        w.sign_in(Credentials {
            username: username.clone(),
            password: password.clone(),
        })
        .await
        .map_err(err)?;
        l.show(w.account(), None);
    }
    l.wake.notify_one();
    state
        .log
        .set_setting(USERNAME, &username)
        .await
        .map_err(err)?;
    keychain(username, move |e| e.set_password(&password))
        .await
        .map_err(|e| {
            format!("Signed in, but the password couldn't be saved ({e}). You'll need to sign in again next time.")
        })
}

#[tauri::command]
pub async fn lookup_sign_out(state: tauri::State<'_, AppState>) -> CmdResult<()> {
    let l = &state.lookups;
    let username = saved_username(&state).await?;
    {
        let mut w = l.worker.lock().await;
        w.sign_out();
        l.show(w.account(), None);
    }
    state.log.set_setting(USERNAME, "").await.map_err(err)?;
    if let Some(u) = username {
        keychain(u, |e| match e.delete_credential() {
            Err(keyring::Error::NoEntry) => Ok(()),
            r => r,
        })
        .await
        .map_err(|e| format!("Signed out, but the saved password couldn't be removed: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn queue_lookups(state: tauri::State<'_, AppState>, ids: Vec<String>) -> CmdResult<()> {
    if saved_username(&state).await?.is_none() {
        return Err("Sign in to QRZ on the Services tab first".into());
    }
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    state
        .log
        .queue_lookups(&ids, ids.len() > 1)
        .await
        .map_err(err)
}

/// What a lookup would fill in for the contact being typed.
#[derive(Serialize)]
pub struct TypedLookup {
    /// False if QRZ has no such call.
    found: bool,
    values: BTreeMap<&'static str, String>,
    error: Option<String>,
}

/// Looks up the call on the entry line. `None` if there is nothing to show:
/// signed out, the call is unfinished, or a later one has been typed.
#[tauri::command]
pub async fn lookup_typed(
    state: tauri::State<'_, AppState>,
    call: String,
    grid: String,
) -> CmdResult<Option<TypedLookup>> {
    let l = &state.lookups;
    let mine = l.typed.fetch_add(1, Ordering::SeqCst) + 1;
    let Some(target) = lookup::typed_call(&call) else {
        return Ok(None);
    };
    let answer = {
        let mut w = l.worker.lock().await;
        if l.typed.load(Ordering::SeqCst) != mine {
            return Ok(None);
        }
        let mut answer = w.look_up(&state.log, &target).await.map_err(err)?;
        if answer == Some(Err(LookupError::Locked)) {
            unlock(&state, &mut w).await;
            answer = w.look_up(&state.log, &target).await.map_err(err)?;
        }
        if let Some(Err(e)) = &answer {
            l.show(w.account(), Some(e.to_string()));
        } else if w.account().lookups_today.is_some() {
            l.show(w.account(), None);
        }
        answer
    };
    Ok(answer.map(|a| match a {
        Ok(Some(s)) => {
            let logged = BTreeMap::from([("call".into(), call), ("grid".into(), grid)]);
            TypedLookup {
                found: true,
                values: lookup::values_for(&logged, &s).into_iter().collect(),
                error: None,
            }
        }
        Ok(None) => TypedLookup {
            found: false,
            values: BTreeMap::new(),
            error: None,
        },
        Err(e) => TypedLookup {
            found: false,
            values: BTreeMap::new(),
            error: Some(e.to_string()),
        },
    }))
}
