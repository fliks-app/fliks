//! Keeps presence in step with the engine's feed (`presence.md` rules 13-17).
use super::{LiveSession, Presence};
use crate::{engine::Feed, state::AppState};
use fliks_engine_core::api::EngineEvent;
use tokio::sync::broadcast::Receiver;

/// Subscribes before the engine starts, so the first `Resync` is never missed. Runs for the process.
pub fn spawn(st: &AppState) {
    let rx = st.engine.subscribe();
    let (qoe, engine, presence) = (st.qoe.clone(), st.engine.clone(), st.presence.clone());
    let st = st.clone();
    // The player reloads before presence forgets the session (`presence.md` rule 28).
    let player = st.clone();
    let on_node_lost = move |live: &crate::presence::LiveSession| {
        crate::stream::emit_to_player(
            &player,
            live,
            crate::events::SseEvent::StreamReload {
                session_id: live.session_id.clone(),
                reason: crate::events::event::ReloadReason::NodeLost,
            },
        );
    };
    let on_end = move |sid: &str| {
        qoe.session_ended(sid);
        let (st, sid) = (st.clone(), sid.to_owned());
        tokio::spawn(async move { st.account_sessions.ended(&st, &sid).await });
    };
    tokio::spawn(run(rx, presence, on_node_lost, on_end, move || {
        engine.resync_events()
    }));
}

/// A lagged receiver lost events: `on_lag` makes the engine reconnect, whose `Resync` repairs it.
/// `on_end` hears every session that ended or was dropped as an orphan (QoE finalizes its tracker);
/// `on_node_lost` hears a session that ended with `node_lost` while it is still in presence.
pub(super) async fn run(
    rx: Receiver<Feed>,
    presence: Presence,
    on_node_lost: impl Fn(&LiveSession),
    on_end: impl Fn(&str),
    on_lag: impl Fn(),
) {
    let on_event = |feed: &Feed| {
        if let Feed::Event(ev) = feed
            && let EngineEvent::SessionEnded { session_id, reason } = &**ev
            && reason == "node_lost"
            && let Some(live) = presence.peek(session_id)
        {
            on_node_lost(&live);
        }
        apply(&presence, feed).iter().for_each(|sid| on_end(sid));
    };
    crate::events::listen("presence feed", rx, on_event, |_| on_lag()).await;
}

/// The sids that left presence.
pub(super) fn apply(presence: &Presence, feed: &Feed) -> Vec<String> {
    match feed {
        Feed::Resync(snaps, listed_at) => presence.resync(snaps, *listed_at),
        Feed::Event(ev) => match &**ev {
            EngineEvent::SessionOpened { session } => {
                presence.restore(session);
                vec![]
            }
            EngineEvent::SessionEnded { session_id, .. } => presence
                .stop(session_id)
                .map(|s| s.session_id)
                .into_iter()
                .collect(),
            _ => vec![],
        },
    }
}
