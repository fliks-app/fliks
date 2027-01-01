//! The cron runner (`scheduler.md` rules 8, 19, 26) and the boot jobs: every run goes through `tasks`.
use super::{bodies, cron, names};
use crate::state::AppState;
use crate::tasks::{self, Entry, NewTask, Origin};

/// One timer per job Rust schedules; the ticked jobs are their own (rule 31). Timers die with the runtime.
pub fn spawn(st: &AppState) {
    let tz = cron::server_tz();
    for &(name, expr, _) in names::CORE
        .iter()
        .filter(|(n, ..)| !names::TICKED.contains(n))
        .chain(names::LIVETV.iter())
    {
        let st = st.clone();
        cron::spawn(expr, tz, chrono::Utc::now, move || fire(st.clone(), name));
    }
    let st = st.clone();
    cron::spawn(names::PRUNE_CRON, tz, chrono::Utc::now, move || {
        let (db, qoe, st) = (st.db.clone(), st.qoe.clone(), st.clone());
        tokio::spawn(async move {
            crate::ingest::books::wake_drain(&st);
            if let Err(e) = tasks::maintenance_prune(&db).await {
                tracing::error!("PruneOldTasks: {e}");
            }
            if let Err(e) = crate::email::prune(&db).await {
                tracing::error!("book_sends prune: {e}");
            }
            if let Err(e) = crate::subtitles::service::prune_stats(&db).await {
                tracing::error!("subtitle provider stats prune: {e}");
            }
            crate::email::keep_alive(&st).await;
            crate::auth::prune_refresh_tokens(&db).await;
            if let Err(e) = crate::acquisition::journal::prune(&db).await {
                tracing::error!("acquisition events prune: {e}");
            }
            qoe.purge_old().await;
        });
    });
}

fn fire(st: AppState, name: &'static str) {
    tokio::spawn(async move {
        tick(&st, name).await;
    });
}

/// A schedule's tick; true when it queued a run (not when the schedule is off, a live TV job has nothing
/// to act on, or the previous run is still active).
pub async fn tick(st: &AppState, name: &str) -> bool {
    if !tasks::enabled(st, name).await || crate::livetv::jobs::idle(st, name).await {
        return false;
    }
    match tasks::scheduled_tick(st, name).await {
        Ok(queued) => queued.outcome == tasks::Outcome::Created,
        Err(e) => {
            tracing::error!("Scheduled {name}: {e}");
            false
        }
    }
}

/// Enqueues a boot job once; a second request while it is active is ignored.
async fn enqueue_boot(st: &AppState, name: &str) {
    let new = NewTask::new(name).origin(Origin::boot());
    if let Err(e) = tasks::enqueue_as(st, new, Entry::Tick).await {
        tracing::warn!("{name}: not queued: {e}");
    }
}

/// Boot: once the engine is up, queues the rescan of the video media `stale_probes` picks (rule 27).
pub async fn rescan_stale_probes(st: AppState) {
    if cron::disabled() {
        return;
    }
    let mut adopted = st.engine.adoptions();
    if !st.engine.enabled() && adopted.changed().await.is_err() {
        return;
    }
    match bodies::stale_probes().fetch_optional(&st.db).await {
        Ok(Some(_)) => enqueue_boot(&st, names::STALE_PROBES).await,
        Ok(None) => {}
        Err(e) => tracing::warn!("{}: not read: {e}", names::STALE_PROBES),
    }
}

/// Boot: queues the one-shot read of the missing content ratings from the providers (rule 37); it records
/// its end, so it never runs twice.
pub async fn ratings_backfill(st: AppState) {
    if cron::disabled() || crate::metadata::ratings::done(&st.db).await {
        return;
    }
    // Bundled providers load while the server boots: give them a minute before the run counts as failed.
    for _ in 0..12 {
        if crate::metadata::ratings::providers_ready(&st) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
    enqueue_boot(&st, names::RATINGS_BACKFILL).await;
}

/// Boot: once the engine is up, queues the one-shot sweep that gives the library's empty image slots a
/// picture from their files (rule 36); it records its end, so it never runs twice.
pub async fn fill_missing_images(st: AppState) {
    if cron::disabled() || crate::media::write::artwork::auto::swept(&st).await {
        return;
    }
    let mut adopted = st.engine.adoptions();
    if !st.engine.enabled() && adopted.changed().await.is_err() {
        return;
    }
    enqueue_boot(&st, names::FILL_IMAGES).await;
}
