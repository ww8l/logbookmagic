//! Works through the lookup queue, one QSO at a time, in the background.

use super::qrz::{Account, Client, Credentials};
use super::{lookup_call, LookupError};
use crate::store::{Applied, Log, Result};
use std::time::Duration;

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

pub struct Worker {
    client: Client,
    credentials: Option<Credentials>,
}

impl Worker {
    pub fn new(url: &str) -> Worker {
        Worker {
            client: Client::new(url),
            credentials: None,
        }
    }

    /// Signs in with new details and keeps them if they work.
    pub async fn sign_in(&mut self, c: Credentials) -> std::result::Result<(), LookupError> {
        self.client.login(&c).await?;
        self.credentials = Some(c);
        Ok(())
    }

    /// Uses saved details, signing in when the first lookup needs it.
    pub fn resume(&mut self, c: Credentials) {
        self.credentials = Some(c);
    }

    pub fn sign_out(&mut self) {
        self.client.sign_out();
        self.credentials = None;
    }

    pub fn account(&self) -> &Account {
        &self.client.account
    }

    /// Handles the next QSO in the queue.
    pub async fn step(&mut self, log: &Log) -> Result<Step> {
        let Some(credentials) = &self.credentials else {
            return Ok(Step {
                filled: 0,
                error: None,
                wait: None,
            });
        };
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
            None => match self.client.lookup(credentials, &call).await {
                Ok(s) => {
                    // Without a subscription the answer is only part of it.
                    if s.is_none() || self.client.account.subscribed_until.is_some() {
                        log.cache_station(&call, s.as_ref()).await?;
                    }
                    (s, PACE)
                }
                Err(e) => {
                    let wait = match &e {
                        LookupError::Offline(_) => Some(OFFLINE),
                        LookupError::Refused(_) => Some(REFUSED),
                        LookupError::Login(_) => None,
                        LookupError::Service(_) => {
                            if next.attempts + 1 >= ATTEMPTS {
                                log.drop_lookup(id).await?;
                            } else {
                                log.postpone_lookup(id, 3600).await?;
                            }
                            Some(PACE)
                        }
                    };
                    return Ok(Step {
                        filled: 0,
                        error: Some(e),
                        wait,
                    });
                }
            },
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
