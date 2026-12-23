//! Library refresh dispatch (`docs/spec/media-servers.md` rules 10-12); callers spawn it and ignore the result.
use super::{PLEX, db, db::Server, emby, has_provider, plex};
use crate::state::AppState;
use futures_util::future::join_all;

async fn refresh(s: &Server) -> Result<(), String> {
    let key = s.api_key.as_deref();
    if s.r#type == PLEX {
        plex::Conn::new(&s.url, key).refresh_library().await
    } else {
        emby::Conn::new(&s.r#type, &s.url, key)
            .refresh_library()
            .await
    }
}

/// Refreshes every enabled server subscribed to `event`; failures are logged, never raised.
pub async fn dispatch(st: &AppState, event: &str) {
    let servers = match db::enabled(&st.db).await {
        Ok(s) => s,
        Err(e) => return tracing::error!(error = %e, event, "media-server dispatch"),
    };
    let targets = servers
        .iter()
        .filter(|s| has_provider(&s.r#type) && s.events.iter().any(|e| e == event));
    join_all(targets.map(|s| async move {
        match refresh(s).await {
            Ok(()) => tracing::info!("Library refresh triggered on {}", s.name),
            Err(e) => tracing::warn!("Failed to dispatch {event} to {}: {e}", s.name),
        }
    }))
    .await;
}

/// Fire-and-forget `dispatch` for the media services.
pub fn dispatch_detached(st: &AppState, event: &'static str) {
    let st = st.clone();
    tokio::spawn(async move { dispatch(&st, event).await });
}
