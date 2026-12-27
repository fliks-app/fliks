//! Plugin crons and triggers (rule 50) and the scheduled-call claimer (rule 55).
use super::runtime::{CallError, State};
use super::scheduled;
use crate::state::AppState;
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum Trigger {
    Started,
    Unknown,
    NotTriggerable,
    AlreadyRunning,
}

fn claim_name(id: &str, job: &str) -> String {
    format!("plugin:{id}:{job}")
}

/// One run of a declared job on its own instance, under its claim.
pub async fn run(st: &AppState, id: &str, name: &str, tick: bool) {
    let Some(claim) = st.jobs.claim(&claim_name(id, name)) else {
        let why = if st.jobs.is_restoring() {
            "a restore is running"
        } else {
            "previous run still in flight"
        };
        // A job that fires every few seconds is expected to meet its own previous run.
        if tick && !st.jobs.is_restoring() {
            tracing::debug!("skipping job \"{name}\" for plugin \"{id}\": {why}");
            return;
        }
        tracing::warn!("skipping job \"{name}\" for plugin \"{id}\" — {why}");
        return;
    };
    run_claimed(st, id, name, claim, tick).await;
}

async fn run_claimed(st: &AppState, id: &str, name: &str, claim: super::Claim, tick: bool) {
    let Some(rt) = st.plugins.rt(id).filter(|r| r.state() == State::Ready) else {
        tracing::warn!("skipping job \"{name}\" for plugin \"{id}\" — process is not ready");
        return;
    };
    match rt.job(name, None).await {
        Ok(()) if tick => tracing::debug!("job \"{name}\" for plugin \"{id}\" completed"),
        Ok(()) => tracing::info!("job \"{name}\" for plugin \"{id}\" completed"),
        Err(e) => {
            let msg = match e {
                CallError::Guest(m) | CallError::Crashed(m) | CallError::Unavailable(m) => m,
                CallError::Timeout => "deadline".into(),
                CallError::Busy => "already running".into(),
            };
            tracing::warn!("job \"{name}\" for plugin \"{id}\" failed: {msg}");
        }
    }
    drop(claim);
}

/// The jobs `id` declares, with the next cron fire and whether a run is in flight.
pub fn list(st: &AppState, id: &str) -> Vec<serde_json::Value> {
    let (tz, now) = (crate::jobs::server_tz(), chrono::Utc::now());
    let active = st.jobs.running_under(&format!("plugin:{id}:"));
    st.plugins
        .registry
        .jobs()
        .into_iter()
        .filter(|(owner, _)| owner == id)
        .map(|(_, j)| {
            let next = crate::jobs::parse_cron(&j.cron)
                .ok()
                .and_then(|c| c.find_next_occurrence(&now.with_timezone(&tz), false).ok())
                .map(|d| d.with_timezone(&chrono::Utc));
            serde_json::json!({
                "name": j.name,
                "labelKey": j.label_key,
                "cron": j.cron,
                "triggerable": j.triggerable,
                "nextRun": next.map(fliks_domain::js::iso),
                "active": active.contains(&j.name),
            })
        })
        .collect()
}

/// `POST /api/plugins/{id}/jobs/{name}/run` and `POST /api/commands`: started detached, or why not.
pub fn trigger(st: &AppState, name: &str) -> Trigger {
    let Some((id, job)) = st.plugins.registry.job(name) else {
        return Trigger::Unknown;
    };
    if !job.triggerable {
        return Trigger::NotTriggerable;
    }
    let Some(claim) = st.jobs.claim(&claim_name(&id, name)) else {
        return Trigger::AlreadyRunning;
    };
    let (st, name) = (st.clone(), name.to_owned());
    tokio::spawn(async move { run_claimed(&st, &id, &name, claim, false).await });
    Trigger::Started
}

/// Claims due calls of ready plugins, one per free task instance; none during a restore.
pub fn spawn_claimer(st: &AppState) {
    let st = st.clone();
    tokio::spawn(async move {
        loop {
            let Ok(host) = st.plugins.host() else { return };
            let env = host.env.clone();
            // Armed before the checks: a wake sent while they run is not lost.
            let mut woken = std::pin::pin!(env.wake.notified());
            woken.as_mut().enable();
            let restoring = st.jobs.is_restoring();
            let mut ids = vec![];
            let mut claimed = false;
            if !restoring {
                for rt in st
                    .plugins
                    .live()
                    .into_iter()
                    .filter(|r| r.state() == State::Ready)
                {
                    let free = rt.task.free();
                    if free == 0 {
                        continue;
                    }
                    ids.push(rt.sh.id.to_string());
                    let lease = env.cfg.deadlines.scheduled + env.cfg.lease_extra;
                    // A key still running is left due: its end wakes the claimer, no push-back.
                    let running = st.jobs.running_under(&format!("plugin-call:{}:", rt.sh.id));
                    let rows =
                        match scheduled::claim(&st.db, &rt.sh.id, free, lease, &running).await {
                            Ok(rows) => rows,
                            Err(e) => {
                                tracing::warn!(
                                    "plugin \"{}\" scheduled calls not claimed: {e}",
                                    rt.sh.id
                                );
                                continue;
                            }
                        };
                    claimed |= !rows.is_empty();
                    for c in rows {
                        let (rt, st) = (rt.clone(), st.clone());
                        tokio::spawn(async move {
                            let id = rt.sh.id.to_string();
                            if c.attempt > scheduled::MAX_ATTEMPTS {
                                tracing::error!(
                                    "plugin \"{id}\" scheduled call {} dropped after {} attempts",
                                    c.key,
                                    c.attempt - 1
                                );
                                log_db(
                                    &id,
                                    "done",
                                    scheduled::done(&st.db, &id, &c.key, c.version).await,
                                );
                                return;
                            }
                            let Some(claim) = st.jobs.claim(&format!("plugin-call:{id}:{}", c.key))
                            else {
                                log_db(
                                    &id,
                                    "release",
                                    scheduled::release(&st.db, &id, &c.key, c.version).await,
                                );
                                return;
                            };
                            match rt
                                .scheduled(c.key.clone(), c.payload, c.attempt as u32)
                                .await
                            {
                                Ok(()) => {
                                    log_db(
                                        &id,
                                        "done",
                                        scheduled::done(&st.db, &id, &c.key, c.version).await,
                                    );
                                }
                                Err(e) => {
                                    tracing::warn!(
                                        "plugin \"{id}\" scheduled call {} failed: {e:?}",
                                        c.key
                                    );
                                    let next = match e {
                                        CallError::Guest(_) => {
                                            scheduled::retry(
                                                &st.db, &id, &c.key, c.version, c.attempt,
                                            )
                                            .await
                                        }
                                        CallError::Busy | CallError::Unavailable(_) => {
                                            scheduled::release(&st.db, &id, &c.key, c.version).await
                                        }
                                        _ => Ok(()),
                                    };
                                    log_db(&id, "retry", next);
                                }
                            }
                            drop(claim);
                            rt.sh.env.wake.notify_one();
                        });
                    }
                }
            }
            let wait = match scheduled::next_due(&st.db, &ids).await {
                Ok(Some(t)) => (t - chrono::Utc::now()).to_std().unwrap_or_default(),
                // Only a schedule, a plugin turning ready or a freed task slot can add work: each wakes.
                Ok(None) if !restoring => Duration::MAX,
                _ => Duration::from_secs(1),
            };
            let floor = if claimed {
                Duration::from_millis(5)
            } else {
                Duration::from_secs(1)
            };
            let _ = tokio::time::timeout(wait.max(floor), woken).await;
        }
    });
}

/// A failed ledger write leaves the call due again or never cleared: say so.
fn log_db(plugin: &str, step: &str, r: sqlx::Result<()>) {
    if let Err(e) = r {
        tracing::warn!("plugin \"{plugin}\" scheduled call {step} not recorded: {e}");
    }
}
