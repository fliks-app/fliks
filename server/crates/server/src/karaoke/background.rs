//! The engine feed, the sweep and the background pass (`docs/spec/karaoke.md` rules 6, 15-17).
use super::jobs::{self, Start};
use super::run::Opts;
use super::{Owner, Shared, aligner, gpu_provider, run, store, verified_providers};
use crate::account_session::QueueState;
use crate::events::event::Repeat;
use crate::sync::MutexExt;
use crate::{engine::Feed, settings, state::AppState};
use fliks_engine_core::api::EngineEvent;
use std::{collections::HashSet, sync::atomic::Ordering, time::Duration};

const WAKE_EVERY: Duration = Duration::from_secs(600);
/// Unattended karaoke jobs the pass keeps queued or running.
const PER_WAKE: i64 = 20;
/// Rows prepared ahead of the playing one for each owner (rule 42).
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
            prune(&st).await;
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

/// Rule 42: the party's list, from its programme while its karaoke display is open.
pub async fn prepare_upcoming(st: &AppState, party: i32) {
    let list = if st.relay.has_display(party) {
        match upcoming_tracks(st, party).await {
            Ok(items) => Some(items),
            Err(e) => return tracing::warn!("karaoke programme of party #{party} not read: {e}"),
        }
    } else {
        None
    };
    feed(st, Owner::Party(party), list).await;
}

/// Rule 42: the session's list, from its queue while a karaoke stage is open over it.
pub async fn prepare_session(st: &AppState, sid: &str) {
    let list = st
        .presence
        .peek(sid)
        .filter(|s| s.karaoke_stage == Some(true))
        .and_then(|s| s.queue)
        .map(|q| next_in_queue(&q, UPCOMING));
    feed(st, Owner::Session(sid.to_owned()), list).await;
}

/// The queue entries to prepare: the next `n` after the current one in play order, wrapping on
/// `repeat: all`, none on `repeat: one`, without the current item or duplicates.
fn next_in_queue(q: &QueueState, n: usize) -> Vec<i32> {
    let ids = &q.item_ids;
    let Some(&current) = usize::try_from(q.index).ok().and_then(|i| ids.get(i)) else {
        return vec![];
    };
    let at = q.index as usize + 1;
    let wrapped = if q.repeat == Repeat::All {
        &ids[..at]
    } else {
        &[]
    };
    let mut seen = HashSet::from([current]);
    ids[at..]
        .iter()
        .chain(wrapped)
        .filter(|id| q.repeat != Repeat::One && seen.insert(**id))
        .filter_map(|id| i32::try_from(*id).ok())
        .take(n)
        .collect()
}

/// Rule 42: sets `owner`'s list (`None`: the owner goes), prepares it and drops the queued rows of
/// the items that left it. Held across the writes so owners never race on one item.
async fn feed(st: &AppState, owner: Owner, want: Option<Vec<i32>>) {
    let mut reg = st.karaoke.upcoming.lock().await;
    if reg.get(&owner) == want.as_ref() {
        return;
    }
    let want = match want {
        Some(w) if settings::flag(&st.db, "karaoke.enabled", false).await => Some(w),
        _ => None,
    };
    let old = match &want {
        Some(w) => reg.insert(owner, w.clone()),
        None => reg.remove(&owner),
    }
    .unwrap_or_default();
    let listed: HashSet<i32> = reg.values().flatten().copied().collect();
    for item in old.into_iter().filter(|i| !listed.contains(i)) {
        if let Err(e) = drop_queued(st, item).await {
            tracing::warn!("karaoke rows of item #{item} not dropped: {e}");
        }
    }
    for item in want.unwrap_or_default() {
        if let Start::Refused(r) =
            jobs::enqueue(st, item, Opts::ALL, jobs::PROGRAMME, None, None).await
        {
            tracing::debug!("karaoke of programme item #{item} not queued: {r:?}");
        }
    }
}

/// Deletes the queued programme-priority rows of `item`: a leased row or a user's stays.
async fn drop_queued(st: &AppState, item: i32) -> sqlx::Result<()> {
    let Some(file) = store::track_file(&st.db, item).await? else {
        return Ok(());
    };
    let dropped = sqlx::query(
        r#"DELETE FROM jobs WHERE kind = ANY($1) AND state = 'queued' AND priority = $2
             AND "mediaFileId" = $3"#,
    )
    .bind(&jobs::KINDS[..])
    .bind(jobs::PROGRAMME)
    .bind(file)
    .execute(&st.db)
    .await?
    .rows_affected();
    if dropped > 0 {
        crate::queue::watch::changed();
        jobs::announce_end(st, item, file).await;
    }
    Ok(())
}

/// Rule 42: drops the owners whose session left presence or whose party display closed.
async fn prune(st: &AppState) {
    let owners: Vec<Owner> = st.karaoke.upcoming.lock().await.keys().cloned().collect();
    for owner in owners {
        let gone = match &owner {
            Owner::Party(p) => !st.relay.has_display(*p),
            Owner::Session(sid) => st.presence.peek(sid).is_none(),
        };
        if gone {
            feed(st, owner, None).await;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(ids: &[i64], index: i64, repeat: Repeat) -> QueueState {
        QueueState {
            item_ids: ids.to_vec(),
            index,
            shuffle: false,
            repeat,
        }
    }

    #[test]
    fn the_next_entries_follow_the_play_order_and_the_repeat_mode() {
        let ids = [1, 2, 3, 2, 4, 5, 6, 7];
        assert_eq!(
            next_in_queue(&queue(&ids, 0, Repeat::Off), 5),
            [2, 3, 4, 5, 6]
        );
        assert_eq!(next_in_queue(&queue(&ids, 6, Repeat::Off), 5), [7]);
        assert_eq!(
            next_in_queue(&queue(&ids, 7, Repeat::All), 5),
            [1, 2, 3, 4, 5]
        );
        assert_eq!(
            next_in_queue(&queue(&ids, 2, Repeat::One), 5),
            Vec::<i32>::new()
        );
        assert_eq!(
            next_in_queue(&queue(&[], 0, Repeat::All), 5),
            Vec::<i32>::new()
        );
        assert_eq!(
            next_in_queue(&queue(&[9], 0, Repeat::All), 5),
            Vec::<i32>::new()
        );
    }
}
