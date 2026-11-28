//! The engine feed, the sweep and the background pass (`docs/spec/karaoke.md` rules 6, 15-17).
use super::jobs::{self, Start};
use super::run::Opts;
use super::{Shared, aligner, gpu_provider, run, store, verified_providers};
use crate::sync::MutexExt;
use crate::{engine::Feed, settings, state::AppState};
use fliks_engine_core::api::EngineEvent;
use std::{sync::atomic::Ordering, time::Duration};

const WAKE_EVERY: Duration = Duration::from_secs(600);
/// Unattended karaoke jobs the pass keeps queued or running.
const PER_WAKE: i64 = 20;
/// Programme rows prepared ahead of the playing one while the party's karaoke display is open.
const UPCOMING: usize = 5;

/// The server's worker may take an unattended `separate`: a verified GPU provider or `background_cpu`,
/// and no unwanted CPU run since the last adoption or settings change.
pub async fn separates_here(st: &AppState) -> bool {
    let features = st.engine.engine_features();
    (settings::flag(&st.db, "karaoke.background_cpu", false).await
        || gpu_provider(&features, &verified_providers(st).await).is_some())
        && !st.karaoke.stopped.load(Ordering::Relaxed)
}

/// Rule 16, minus the budget: the pass runs (queue pause and window included) and a worker, remote or
/// this server's, takes its separations.
pub async fn allowed(st: &AppState) -> bool {
    settings::flag(&st.db, "karaoke.enabled", false).await
        && settings::flag(&st.db, "karaoke.background", true).await
        && super::caps(st).await.separate
        && matches!(crate::queue::settings::load(&st.db).await, Ok(q) if !q.paused && q.open_now())
        && (separates_here(st).await || super::remote::eligible_workers(st).await > 0)
}

pub fn spawn(st: &AppState) {
    let sweeper = st.clone();
    tokio::spawn(async move {
        if let Err(e) = store::drop_missing(&sweeper.db).await {
            tracing::warn!("karaoke rows of missing files not dropped: {e}");
        }
        if let Err(e) = store::sweep(&sweeper).await {
            tracing::warn!("karaoke sweep failed: {e}");
        }
    });
    tokio::spawn(follow(st.clone()));
    tokio::spawn(pass_loop(st.clone()));
    super::worker::spawn(st);
}

/// Re-emits the engine's model events; any of them, or a gap in the feed, drops the cached models.
async fn follow(st: AppState) {
    let mut feed = st.engine.subscribe();
    loop {
        let event = match feed.recv().await {
            Ok(Feed::Event(e)) => e,
            Ok(Feed::Resync(..)) => {
                super::forget_models(&st);
                continue;
            }
            Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                tracing::debug!("karaoke model feed lagged by {n} events");
                super::forget_models(&st);
                continue;
            }
            Err(_) => return,
        };
        let EngineEvent::ModelChanged { model } = &*event else {
            continue;
        };
        super::forget_models(&st);
        if let Ok(v) = serde_json::to_value(model) {
            super::emit_model(&st, v).await;
        }
    }
}

async fn pass_loop(st: AppState) {
    let mut adopted = st.engine.adoptions();
    let timed = !crate::jobs::cron_disabled();
    let mut again = false;
    loop {
        if !again {
            tokio::select! {
                () = tokio::time::sleep(WAKE_EVERY), if timed => {}
                changed = adopted.changed() => {
                    if changed.is_err() { return }
                    super::forget_models(&st);
                    restart(&st.karaoke);
                }
                () = st.karaoke.wake.notified() => restart(&st.karaoke),
                () = st.karaoke.kick.notified() => {}
            }
            aligner::auto_download(&st).await;
        }
        // A pass that queued a track tops the queue up again at once.
        again = match pass(&st).await {
            Ok(n) => n > 0,
            Err(e) => {
                tracing::warn!("karaoke background pass failed: {e}");
                false
            }
        };
    }
}

/// An adoption or a settings change: the CPU stop and the skipped tracks start over.
fn restart(k: &Shared) {
    k.stopped.store(false, Ordering::Relaxed);
    k.skipped.lock_clean().clear();
}

/// Rules 16 and 17: keeps [`PER_WAKE`] unattended chains queued; how many it queued.
async fn pass(st: &AppState) -> Result<usize, sqlx::Error> {
    if !allowed(st).await {
        return Ok(0);
    }
    let Some(current) = super::remote::current_model(st).await else {
        return Ok(0);
    };
    // A job of an older model version would fail `model` on every up-to-date worker.
    drop_stale_separations(st, &super::remote::profile_of(&current)).await?;
    let budget = super::budget_bytes(st).await;
    let mut active: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM jobs WHERE kind = ANY($1) AND state IN ('queued', 'leased') AND priority < $2"#,
    )
    .bind(&jobs::KINDS[..])
    .bind(jobs::ATTENDED)
    .fetch_one(&st.db)
    .await?;
    let sync = super::caps(st).await.align;
    let mut queued = 0;
    for item in store::unprepared(&st.db, &skip_list(&st.karaoke), PER_WAKE, &current, sync).await?
    {
        if active >= PER_WAKE || store::total(&st.db).await? >= budget / 10 * 9 {
            break;
        }
        match jobs::enqueue(st, item, Opts::ALL, jobs::BACKGROUND, None, None).await {
            Start::Queued => {
                active += 1;
                queued += 1;
            }
            // Nothing to do or refused: left alone until the next adoption or settings change.
            _ => {
                st.karaoke.skipped.lock_clean().insert(item);
            }
        }
    }
    Ok(queued)
}

/// Deletes the pass's queued `separate` jobs of another profile than `profile`; how many.
pub async fn drop_stale_separations(st: &AppState, profile: &str) -> sqlx::Result<u64> {
    let dropped: Vec<(Option<i32>, serde_json::Value)> = sqlx::query_as(
        r#"DELETE FROM jobs WHERE kind = 'separate' AND state = 'queued' AND "profileHash" <> $1
             AND priority < $2 RETURNING "mediaFileId", payload"#,
    )
    .bind(profile)
    .bind(jobs::ATTENDED)
    .fetch_all(&st.db)
    .await?;
    if !dropped.is_empty() {
        crate::queue::watch::changed();
    }
    for (file, payload) in &dropped {
        if let Some(f) = *file
            && let Some(meta) = jobs::meta_of(st, payload, f).await
        {
            jobs::announce_end(st, meta.item, f).await;
        }
    }
    Ok(dropped.len() as u64)
}

fn skip_list(k: &Shared) -> Vec<i32> {
    k.skipped.lock_clean().iter().copied().collect()
}

/// Rule 37: prepares the next programme tracks while the party's karaoke display is open.
pub async fn prepare_upcoming(st: &AppState, party: i32) {
    if !st.relay.has_display(party) || !settings::flag(&st.db, "karaoke.enabled", false).await {
        st.karaoke.upcoming.lock_clean().remove(&party);
        return;
    }
    let items = match upcoming_tracks(st, party).await {
        Ok(items) => items,
        Err(e) => return tracing::warn!("karaoke programme of party #{party} not read: {e}"),
    };
    {
        let mut last = st.karaoke.upcoming.lock_clean();
        if last.get(&party) == Some(&items) {
            return;
        }
        last.insert(party, items.clone());
    }
    for item in items {
        if let Start::Refused(r) =
            jobs::enqueue(st, item, Opts::ALL, jobs::PROGRAMME, None, None).await
        {
            tracing::debug!("karaoke of programme item #{item} not queued: {r:?}");
        }
    }
}

/// The track items of the programme after the playing row, at most [`UPCOMING`].
async fn upcoming_tracks(st: &AppState, party: i32) -> sqlx::Result<Vec<i32>> {
    let ids = crate::party::upcoming_items(st, party).await?;
    sqlx::query_scalar(
        r#"SELECT t.id FROM unnest($1::int[]) WITH ORDINALITY t(id, n)
           JOIN track_details td ON td."itemId" = t.id ORDER BY t.n LIMIT $2"#,
    )
    .bind(&ids)
    .bind(UPCOMING as i64)
    .fetch_all(&st.db)
    .await
}

/// Rule 41: queues the re-processing of the outdated tracks as one batch of unattended chains.
pub(super) async fn realign(st: AppState, items: Vec<aligner::Stale>) {
    let batch = chrono::Utc::now().timestamp_millis();
    // Stems are separated again only where some worker may separate in the background.
    let separate = (separates_here(&st).await || super::remote::eligible_workers(&st).await > 0)
        && store::total(&st.db).await.unwrap_or(i64::MAX) < super::budget_bytes(&st).await / 10 * 9;
    for stale in items {
        let item = stale.item;
        let present = match store::track_file(&st.db, item).await {
            Ok(Some(f)) => run::stems_present(&st, f).await,
            _ => false,
        };
        if !separate && !present {
            continue;
        }
        let opts = Opts {
            separate,
            ..Opts::ALL
        };
        if let Start::Refused(r) =
            jobs::enqueue(&st, item, opts, jobs::BACKGROUND, None, Some(batch)).await
        {
            tracing::debug!("karaoke re-processing of item #{item} not queued: {r:?}");
        }
    }
}
