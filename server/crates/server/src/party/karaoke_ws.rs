//! Karaoke socket of a party (`docs/spec/karaoke.md` rule 30): the host's display socket marks its display as
//! present; whatever a socket sends is dropped.
use super::routes::{R, fail, host_of, member_row, require_open};
use crate::{
    events::credential,
    http::{AppError, auth::SessionAuthed, validate::PathParams},
    state::AppState,
    sync::MutexExt,
};
use axum::{
    extract::{
        Query, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    response::Response,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_BYTES: usize = 4096;
const RECHECK: Duration = Duration::from_secs(5);
/// A socket silent this long (no frame, no pong to the recheck ping) is half-open and closed.
const SILENT: Duration = Duration::from_secs(15);
/// Sockets one user may hold open on one party (a phone and a TV, with room to reconnect).
const MAX_SOCKETS: usize = 4;

/// The display sockets open on each party, and how many sockets each member holds.
#[derive(Clone, Default)]
pub struct Relay(
    Arc<Mutex<HashMap<i32, usize>>>,
    Arc<Mutex<HashMap<(i32, i32), usize>>>,
);

/// One open socket of a member; the count drops with it.
struct Slot(Relay, (i32, i32));

impl Drop for Slot {
    fn drop(&mut self) {
        let mut all = self.0.1.lock_clean();
        if let Some(n) = all.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                all.remove(&self.1);
            }
        }
    }
}

impl Relay {
    fn open(&self, party: i32, user: i32) -> Option<Slot> {
        let mut all = self.1.lock_clean();
        let n = all.entry((party, user)).or_default();
        if *n >= MAX_SOCKETS {
            return None;
        }
        *n += 1;
        Some(Slot(self.clone(), (party, user)))
    }

    /// The party's host has a karaoke display open.
    pub fn has_display(&self, party: i32) -> bool {
        self.0.lock_clean().contains_key(&party)
    }

    fn add(&self, party: i32) {
        *self.0.lock_clean().entry(party).or_default() += 1;
    }

    fn remove(&self, party: i32) {
        let mut all = self.0.lock_clean();
        if let Some(n) = all.get_mut(&party) {
            *n -= 1;
            if *n == 0 {
                all.remove(&party);
            }
        }
    }
}

/// `GET /api/parties/{id}/karaoke/ws?role=singer|display`: only the party host opens a `display`; `singer`, the
/// default, is accepted and ignored. The credential is the session (cookie, Bearer or `?token=`) or an events `?ticket=`.
#[utoipa::path(get, path = "/api/parties/{id}/karaoke/ws", responses((status = 101)))]
pub async fn karaoke_ws(
    State(st): State<AppState>,
    session: Result<SessionAuthed, AppError>,
    PathParams(id): PathParams<i32>,
    Query(q): Query<HashMap<String, String>>,
    ws: WebSocketUpgrade,
) -> R<Response> {
    let (user, _) = credential(&st, q.get("ticket").cloned(), session).await?;
    let row = member_row(&st, id, user).await?;
    require_open(&row)?;
    let display = match q.get("role").map(String::as_str) {
        Some("display") => true,
        Some("singer") | None => false,
        _ => return Err(fail(StatusCode::BAD_REQUEST, "party.error_invalid")),
    };
    if display && host_of(&st, &row) != user {
        return Err(fail(StatusCode::FORBIDDEN, "party.error_not_host"));
    }
    let slot = st
        .relay
        .open(id, user)
        .ok_or_else(|| fail(StatusCode::TOO_MANY_REQUESTS, "party.error_rate_limited"))?;
    Ok(ws
        .max_message_size(MAX_BYTES)
        .max_frame_size(MAX_BYTES)
        .on_upgrade(move |s| serve(st, id, user, display, slot, s)))
}

async fn serve(st: AppState, party: i32, user: i32, display: bool, _slot: Slot, mut ws: WebSocket) {
    if display {
        st.relay.add(party);
        crate::karaoke::upcoming(&st, party);
    }
    let mut recheck = tokio::time::interval(RECHECK);
    let mut heard = Instant::now();
    loop {
        tokio::select! {
            msg = ws.recv() => {
                if matches!(msg, Some(Ok(_))) {
                    heard = Instant::now();
                }
                if matches!(msg, Some(Ok(Message::Close(_)) | Err(_)) | None) {
                    break;
                }
            }
            _ = recheck.tick() => {
                if heard.elapsed() > SILENT || ws.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
                let host = st.parties.brief(party).is_some_and(|b| b.host_id == user);
                if !st.parties.has_user(party, user) || (display && !host) {
                    break;
                }
            }
        }
    }
    if display {
        st.relay.remove(party);
        if !st.relay.has_display(party) {
            crate::karaoke::upcoming(&st, party);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_member_holds_a_few_sockets_and_a_closed_one_frees_its_place() {
        let r = Relay::default();
        let held: Vec<_> = (0..MAX_SOCKETS).filter_map(|_| r.open(1, 7)).collect();
        assert_eq!(held.len(), MAX_SOCKETS);
        assert!(r.open(1, 7).is_none());
        assert!(r.open(1, 8).is_some() && r.open(2, 7).is_some());
        drop(held);
        assert!(r.open(1, 7).is_some());
    }

    #[test]
    fn a_party_has_a_display_while_one_socket_is_open() {
        let r = Relay::default();
        r.add(1);
        r.add(1);
        r.remove(1);
        assert!(r.has_display(1) && !r.has_display(2));
        r.remove(1);
        assert!(!r.has_display(1));
    }
}
