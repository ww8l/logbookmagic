//! Works through the lookup queue, one QSO at a time, in the background.

use super::qrz::{Account, Client, Credentials};
use super::{lookup_call, LookupError, Station};
use crate::store::{Applied, Log, Result};
use std::time::{Duration, Instant};

/// Between requests, to go easy on the service.
const PACE: Duration = Duration::from_secs(1);
/// With nothing to do.
const IDLE: Duration = Duration::from_secs(2);
/// After losing the connection.
const OFFLINE: Duration = Duration::from_secs(60);
/// After the service refuses the account.
const REFUSED: Duration = Duration::from_secs(24 * 3600);
/// One QSO's lookup is tried this many times, an hour apart.
const ATTEMPTS: i64 = 5;

/// What one step did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// Fields filled in the QSO just handled.
    pub filled: usize,
    /// Set if the lookup failed.
    pub error: Option<LookupError>,
    /// How long to wait before the next step. `None`: until the sign-in
    /// changes.
    pub wait: Option<Duration>,
}

impl Step {
    fn next(filled: usize, wait: Duration) -> Step {
        Step {
            filled,
            error: None,
            wait: Some(wait),
        }
    }
}

enum SignIn {
    Out,
    /// Signed in earlier; the saved password hasn't been read yet.
    Locked,
    In(Credentials),
}

pub struct Worker {
    client: Client,
    sign_in: SignIn,
    asked_at: Option<Instant>,
    /// The last failure, until it is worth asking again. No time means not
    /// until the sign-in changes.
    held: Option<(LookupError, Option<Instant>)>,
}

/// How long to leave the service alone after a failure. `None`: until the
/// sign-in changes.
fn hold(e: &LookupError) -> Option<Duration> {
    match e {
        LookupError::Offline(_) => Some(OFFLINE),
        LookupError::Refused(_) => Some(REFUSED),
        LookupError::Login(_) | LookupError::Locked => None,
        LookupError::Service(_) => Some(PACE),
    }
}

impl Worker {
    pub fn new(url: &str) -> Worker {
        Worker {
            client: Client::new(url),
            sign_in: SignIn::Out,
            asked_at: None,
            held: None,
        }
    }

    /// Signs in with new details and keeps them if they work.
    pub async fn sign_in(&mut self, c: Credentials) -> std::result::Result<(), LookupError> {
        self.client.login(&c).await?;
        self.sign_in = SignIn::In(c);
        self.held = None;
        Ok(())
    }

    /// Uses saved details, signing in when the first lookup needs it.
    pub fn resume(&mut self, c: Credentials) {
        self.sign_in = SignIn::In(c);
        self.held = None;
    }

    /// Someone is signed in, but the password is still in secure storage,
    /// where reading it may interrupt them. Cached answers are used as they
    /// are; the first lookup that has to ask the service gives
    /// [`LookupError::Locked`], and then [`Self::resume`] carries on.
    pub fn resume_locked(&mut self) {
        self.sign_in = SignIn::Locked;
        self.held = None;
    }

    pub fn sign_out(&mut self) {
        self.client.sign_out();
        self.sign_in = SignIn::Out;
        self.held = None;
    }

    pub fn account(&self) -> &Account {
        &self.client.account
    }

    fn held(&self) -> Option<&LookupError> {
        let (e, until) = self.held.as_ref()?;
        until.is_none_or(|t| Instant::now() < t).then_some(e)
    }

    /// Asks the service, no more than once a second, and keeps the answer.
    async fn fetch(
        &mut self,
        log: &Log,
        call: &str,
    ) -> Result<std::result::Result<Option<Station>, LookupError>> {
        let SignIn::In(c) = &self.sign_in else {
            return Ok(Err(LookupError::Locked));
        };
        if let Some(t) = self.asked_at {
            tokio::time::sleep(PACE.saturating_sub(t.elapsed())).await;
        }
        let answer = self.client.lookup(c, call).await;
        self.asked_at = Some(Instant::now());
        match &answer {
            Ok(s) => {
                self.held = None;
                // Without a subscription the answer is only part of it.
                if s.is_none() || self.client.account.subscribed_until.is_some() {
                    log.cache_station(call, s.as_ref()).await?;
                }
            }
            Err(e) => self.held = Some((e.clone(), hold(e).map(|d| Instant::now() + d))),
        }
        Ok(answer)
    }

    /// Looks up a call for a contact still being typed. `call` is one from
    /// [`lookup_call`]. After a failure it answers with the same one at once,
    /// until it is worth asking again. `None` when signed out.
    pub async fn look_up(
        &mut self,
        log: &Log,
        call: &str,
    ) -> Result<Option<std::result::Result<Option<Station>, LookupError>>> {
        if matches!(self.sign_in, SignIn::Out) {
            return Ok(None);
        }
        if let Some(s) = log.cached_station(call).await? {
            return Ok(Some(Ok(s)));
        }
        if let Some(e) = self.held() {
            return Ok(Some(Err(e.clone())));
        }
        self.fetch(log, call).await.map(Some)
    }

    /// Handles the next QSO in the queue.
    pub async fn step(&mut self, log: &Log) -> Result<Step> {
        if matches!(self.sign_in, SignIn::Out) {
            return Ok(Step {
                filled: 0,
                error: None,
                wait: None,
            });
        }
        let Some(next) = log.next_lookup().await? else {
            return Ok(Step::next(0, IDLE));
        };
        let id = &next.qso.id;
        let call = next.qso.get("call").and_then(lookup_call);
        let Some(call) = call.filter(|_| !next.qso.deleted) else {
            log.drop_lookup(id).await?;
            return Ok(Step::next(0, Duration::ZERO));
        };

        let (station, wait) = match log.cached_station(&call).await? {
            Some(s) => (s, Duration::ZERO),
            None => {
                // A lookup while typing may already have been turned away.
                if let Some(e @ (LookupError::Login(_) | LookupError::Refused(_))) = self.held() {
                    return Ok(Step {
                        filled: 0,
                        error: Some(e.clone()),
                        wait: hold(e),
                    });
                }
                match self.fetch(log, &call).await? {
                    Ok(s) => (s, PACE),
                    Err(e) => {
                        if matches!(e, LookupError::Service(_)) {
                            if next.attempts + 1 >= ATTEMPTS {
                                log.drop_lookup(id).await?;
                            } else {
                                log.postpone_lookup(id, 3600).await?;
                            }
                        }
                        return Ok(Step {
                            filled: 0,
                            wait: hold(&e),
                            error: Some(e),
                        });
                    }
                }
            }
        };
        let filled = match station {
            None => {
                log.drop_lookup(id).await?;
                0
            }
            Some(s) => match log.apply_station(id, &call, &s).await? {
                Applied::Done(f) => f.len(),
                // Still queued; the next step uses the new call.
                Applied::CallChanged => 0,
            },
        };
        Ok(Step::next(filled, wait))
    }
}
