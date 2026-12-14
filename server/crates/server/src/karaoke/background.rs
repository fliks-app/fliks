//! The engine feed, the sweep and the background pass (`docs/spec/karaoke.md` rules 6, 15-17).
use super::jobs::{self, Start};
use super::run::Opts;
use super::{Held, Owner, Registry, Shared, aligner, gpu_provider, run, store, verified_providers};
use crate::account_session::QueueState;
use crate::events::event::Repeat;
use crate::libraries::acl::{Visibility, parts};
use crate::presence::{now_ms, ttl_ms};
use crate::remote::dto::QUEUE_MAX;
use crate::sync::MutexExt;
use crate::{engine::Feed, settings, state::AppState};
use fliks_engine_core::api::EngineEvent;
use std::collections::HashSet;
use std::{sync::atomic::Ordering, time::Duration};

const WAKE_EVERY: Duration = Duration::from_secs(600);
/// Unattended karaoke jobs the pass keeps queued or running.
const PER_WAKE: i64 = 20;
/// Items an owner prepares ahead of the playing one (rule 42).
const UPCOMING: usize = 5;

/// The server's worker may take an unattended `separate`: a verified GPU provider or `background_cpu`,
/// and no unwanted CPU run since the last adoption or settings change.
pub async fn separates_here(st: &AppState) -> bool {
    let features = st.engine.engine_features();
    (settings::flag(&st.db, "karaoke.background_cpu", false).await
        || gpu_provider(&features, &verified_providers(st).await).is_some())
        && !st.karaoke.stopped.load(Ordering::Relaxed)
}

/// A worker, remote or this server's, takes unattended separations.
async fn separations_taken(st: &AppState) -> bool {
    separates_here(st).await || super::remote::eligible_workers(st).await > 0
}

/// Rule 16, minus the budget and the workers: the pass runs (queue pause and window included).
async fn runs(st: &AppState) -> bool {
    settings::flag(&st.db, "karaoke.enabled", false).await
        && settings::flag(&st.db, "karaoke.background", true).await
        && super::caps(st).await.separate
        && matches!(crate::queue::settings::load(&st.db).await, Ok(q) if !q.paused && q.open_now())
}

/// Rule 16, minus the budget: the pass runs and a worker takes its separations.
pub async fn allowed(st: &AppState) -> bool {
    runs(st).await && separations_taken(st).await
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
            prune(&st, now_ms()).await;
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
    if !runs(st).await {
        return Ok(0);
    }
    // Without a worker for separations the pass still aligns lyrics that came after the stems.
    let separate = separations_taken(st).await;
    let sync = super::caps(st).await.align;
    if !separate && !sync {
        return Ok(0);
    }
    let Some(current) = super::remote::current_model(st).await else {
        return Ok(0);
    };
    // A job of an older model version would fail `model` on every up-to-date worker.
    drop_stale_separations(st, &super::remote::profile_of(&current)).await?;
    let budget = super::budget_bytes(st).await;
    let mut active: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM tasks WHERE kind = ANY($1) AND state IN ('queued', 'running') AND priority < $2"#,
    )
    .bind(&jobs::KINDS[..])
    .bind(jobs::ATTENDED)
    .fetch_one(&st.db)
    .await?;
    let mut queued = 0;
    let skip = skip_list(&st.karaoke);
    for item in store::unprepared(&st.db, &skip, PER_WAKE, &current, separate, sync).await? {
        if active >= PER_WAKE || store::total(&st.db).await? >= budget / 10 * 9 {
            break;
        }
        let opts = Opts {
            separate,
            ..Opts::ALL
        };
        match jobs::enqueue(st, item, opts, jobs::BACKGROUND, None, None, false).await {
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
        r#"DELETE FROM tasks t USING worker_jobs w WHERE w."taskId" = t.id AND t.kind = 'separate'
             AND t.state = 'queued' AND w."profileHash" <> $1 AND t.priority < $2
           RETURNING t."mediaFileId", t.payload"#,
    )
    .bind(profile)
    .bind(jobs::ATTENDED)
    .fetch_all(&st.db)
    .await?;
    if !dropped.is_empty() {
        crate::tasks::exec::worker::woke(st);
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

/// Rule 42: the party's entry, from its programme while its karaoke display is open.
pub async fn prepare_upcoming(st: &AppState, party: i32) {
    let mut reg = st.karaoke.upcoming.lock().await;
    let want = if st.relay.has_display(party) {
        match party_held(st, party).await {
            Ok(h) => Some(h),
            Err(e) => return tracing::warn!("karaoke programme of party #{party} not read: {e}"),
        }
    } else {
        None
    };
    apply(st, &mut reg, Owner::Party(party), want).await;
}

/// Rule 42: the entry of the session's owner, from its queue while a karaoke stage is open over it.
pub async fn prepare_session(st: &AppState, sid: &str) {
    let mut reg = st.karaoke.upcoming.lock().await;
    let Some(s) = st.presence.peek(sid) else {
        return;
    };
    let Some(owner) = Owner::of(&s) else {
        return;
    };
    match s.karaoke_stage {
        Some(true) => {
            reg.staged.insert(owner.clone(), now_ms());
        }
        // A closed stage leaves no timestamp, entry or not.
        Some(false) => {
            reg.staged.remove(&owner);
        }
        None => {}
    }
    // Only a closed stage drops the entry: an unknown stage or a missing queue keeps it.
    let want = match (s.karaoke_stage, s.queue, s.user_id) {
        (Some(true), Some(q), Some(user)) => match session_held(st, &q, user).await {
            Ok(h) => Some(h),
            Err(e) => return tracing::warn!("karaoke queue of session {sid} not read: {e}"),
        },
        (Some(false), ..) => None,
        _ => return,
    };
    apply(st, &mut reg, owner, want).await;
}

/// Rule 42: the check after a stop, at `now`.
pub(super) async fn release(st: &AppState, owner: Owner, now: f64) {
    let mut reg = st.karaoke.upcoming.lock().await;
    if reg.held.contains_key(&owner) && gone(st, &reg, &owner, now) {
        apply(st, &mut reg, owner, None).await;
    }
}

/// Rule 42: drops, at `now`, the owners whose stage stopped beating or whose display closed.
pub async fn prune(st: &AppState, now: f64) {
    let mut reg = st.karaoke.upcoming.lock().await;
    let owners: Vec<Owner> = reg
        .held
        .keys()
        .filter(|o| gone(st, &reg, o, now))
        .cloned()
        .collect();
    for owner in owners {
        apply(st, &mut reg, owner, None).await;
    }
}

fn gone(st: &AppState, reg: &Registry, owner: &Owner, now: f64) -> bool {
    match owner {
        Owner::Party(p) => !st.relay.has_display(*p),
        Owner::Session { .. } => reg.staged.get(owner).is_none_or(|t| now - t > ttl_ms()),
    }
}

/// Sets `owner`'s entry (`None`: it goes), queues its list and drops what no owner holds any more.
async fn apply(st: &AppState, reg: &mut Registry, owner: Owner, want: Option<Held>) {
    if reg.held.get(&owner) == want.as_ref() {
        return;
    }
    let want = match want {
        Some(w) if settings::flag(&st.db, "karaoke.enabled", false).await => Some(w),
        _ => None,
    };
    let old = match &want {
        Some(w) => reg.held.insert(owner, w.clone()),
        None => {
            reg.staged.remove(&owner);
            reg.held.remove(&owner)
        }
    }
    .unwrap_or_default();
    let held: HashSet<i32> = reg.held.values().flat_map(Held::items).collect();
    for item in old.items().filter(|i| !held.contains(i)) {
        if let Err(e) = jobs::drop_upcoming(st, item).await {
            tracing::warn!("karaoke rows of item #{item} not dropped: {e}");
        }
    }
    for item in want.map(|w| w.upcoming).unwrap_or_default() {
        if let Start::Refused(r) =
            jobs::enqueue(st, item, Opts::ALL, jobs::PROGRAMME, None, None, true).await
        {
            tracing::debug!("karaoke of upcoming item #{item} not queued: {r:?}");
        }
    }
}

/// The playing item and the next track items of the programme.
async fn party_held(st: &AppState, party: i32) -> sqlx::Result<Held> {
    let (current, ids) = crate::party::upcoming_items(st, party).await?;
    Ok(Held {
        current,
        upcoming: first_tracks(st, &ids, None).await?,
    })
}

/// The queue's current entry and its next tracks the user may open.
async fn session_held(st: &AppState, q: &QueueState, user: i32) -> sqlx::Result<Held> {
    let current = usize::try_from(q.index)
        .ok()
        .and_then(|i| q.item_ids.get(i))
        .and_then(|id| i32::try_from(*id).ok());
    let vis = crate::requests::services::visibility_of_user(st, user).await?;
    Ok(Held {
        current,
        upcoming: first_tracks(st, &next_in_queue(q), Some(&vis)).await?,
    })
}

/// The first [`UPCOMING`] of `ids` that are tracks, visible to `vis` when given.
async fn first_tracks(
    st: &AppState,
    ids: &[i32],
    vis: Option<&Visibility>,
) -> sqlx::Result<Vec<i32>> {
    let (libs, max_age, unrated) = parts(vis);
    sqlx::query_scalar(
        r#"SELECT t.id FROM unnest($1::int[]) WITH ORDINALITY t(id, n)
           JOIN items i ON i.id = t.id JOIN media m ON m.id = i."mediaId" AND m.type = 'album'
           JOIN track_details td ON td."itemId" = t.id
           WHERE $3::int[] IS NULL OR media_visible(m."libraryId", m.type, m."ageRating", $3, $4, $5)
           ORDER BY t.n LIMIT $2"#,
    )
    .bind(ids)
    .bind(UPCOMING as i64)
    .bind(libs)
    .bind(max_age)
    .bind(unrated)
    .fetch_all(&st.db)
    .await
}

/// The entries after the current one, deduplicated; a full queue is a window, so it never wraps.
fn next_in_queue(q: &QueueState) -> Vec<i32> {
    let ids = &q.item_ids;
    let Some(&current) = usize::try_from(q.index).ok().and_then(|i| ids.get(i)) else {
        return vec![];
    };
    let at = q.index as usize + 1;
    let wrapped = if q.repeat == Repeat::All && ids.len() < QUEUE_MAX {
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
        .collect()
}

/// Rule 41: queues the re-processing of the outdated tracks as one batch of unattended chains.
pub(super) async fn realign(st: AppState, items: Vec<aligner::Stale>) {
    let batch = chrono::Utc::now().timestamp_millis();
    // Stems are separated again only where some worker may separate in the background.
    let separate = separations_taken(&st).await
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
            jobs::enqueue(&st, item, opts, jobs::BACKGROUND, None, Some(batch), false).await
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
            fade_out: 0.0,
        }
    }

    #[test]
    fn the_next_entries_follow_the_play_order_and_the_repeat_mode() {
        let ids = [1, 2, 3, 2, 4, 5, 6, 7];
        let next = |q: QueueState| next_in_queue(&q);
        assert_eq!(next(queue(&ids, 0, Repeat::Off)), [2, 3, 4, 5, 6, 7]);
        assert_eq!(next(queue(&ids, 6, Repeat::Off)), [7]);
        assert_eq!(next(queue(&ids, 7, Repeat::All)), [1, 2, 3, 4, 5, 6]);
        assert_eq!(next(queue(&ids, 2, Repeat::One)), Vec::<i32>::new());
        assert_eq!(next(queue(&[], 0, Repeat::All)), Vec::<i32>::new());
        assert_eq!(next(queue(&[9], 0, Repeat::All)), Vec::<i32>::new());
        // A full wire queue is a window of a longer one: its start is not what follows its end.
        let window: Vec<i64> = (1..=QUEUE_MAX as i64).collect();
        let last = QUEUE_MAX as i64 - 1;
        assert_eq!(next(queue(&window, last, Repeat::All)), Vec::<i32>::new());
    }
}
