//! Adding to and removing from the programme, the party's one queue (`docs/spec/watch-party.md`,
//! Programme; `docs/spec/karaoke.md` rule 37).
use super::{
    db,
    dto::{AddIn, MAX_PROGRAMME, PartyDto},
    registry::hold,
    routes::{
        Edit, R, dto, edit_held, fail, host_of, member_row, not_found, require_open, row_of,
        vet_items,
    },
};
use crate::{
    http::{
        auth::{Authed, SessionAuthed},
        validate::{PathParams, ValidJson},
    },
    libraries::acl::{assert_media_accessible, visibility},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{delete, post},
};
use fliks_domain::party::{Item, Policy, Rule, Where, same_row};

const DEFAULT_QUEUE_CAP: usize = 2;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/parties/{id}/programme/items", post(add_items))
        .route(
            "/api/parties/{id}/programme/items/{itemId}",
            delete(remove_item),
        )
}

async fn queue_cap(st: &AppState) -> usize {
    crate::settings::text(&st.db, "karaoke.queue_cap")
        .await
        .ok()
        .flatten()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(DEFAULT_QUEUE_CAP)
        .clamp(1, 20)
}

/// What a user may do to a party's programme.
pub struct Gate {
    pub host: bool,
    /// The caller's additions go by turn.
    pub rotation: bool,
    pub cap: usize,
}

async fn gate_of(st: &AppState, row: &super::db::Row, me: i32) -> R<Gate> {
    let host = host_of(st, row) == me;
    if !host && row.policy != Policy::Everyone {
        return Err(fail(StatusCode::FORBIDDEN, "party.error_host_only"));
    }
    Ok(Gate {
        host,
        rotation: !host && row.rotation,
        cap: queue_cap(st).await,
    })
}

/// Whether `me` may add to the open party `id`: a member, the host or under policy `everyone`.
pub async fn check_add(st: &AppState, me: i32, id: i32) -> R<Gate> {
    let row = member_row(st, id, me).await?;
    require_open(&row)?;
    gate_of(st, &row, me).await
}

/// Every member of party `id` can open `items`, as the programme requires of each row it takes in.
pub async fn vet_for(st: &AppState, a: &Authed, id: i32, items: &[Item]) -> R<()> {
    let vis = visibility(&st.db, a).await?;
    for item in items {
        assert_media_accessible(&st.db, item.media_id, &vis).await?;
    }
    vet_items(st, id, items, &vis).await
}

/// Whether `me` hosts party `id`; not a member of it is the 404 of an unknown party.
pub async fn is_host(st: &AppState, me: i32, id: i32) -> R<bool> {
    let row = member_row(st, id, me).await?;
    Ok(host_of(st, &row) == me)
}

/// `me` is a member of party `id`, else the 404 of an unknown party.
pub async fn assert_member(st: &AppState, me: i32, id: i32) -> R<()> {
    member_row(st, id, me).await.map(drop)
}

/// The owner and every guest of the party.
pub async fn audience(st: &AppState, id: i32) -> sqlx::Result<Vec<i32>> {
    match db::get(&st.db, id).await? {
        Some(row) => super::registry::members_of(st, &row).await,
        None => Ok(vec![]),
    }
}

/// Adds rows right after the playing one or at the end; a member of a party that takes turns has
/// them placed by turn, within `karaoke.queue_cap` upcoming rows.
#[utoipa::path(post, path = "/api/parties/{id}/programme/items", responses((status = 200)))]
pub async fn add_items(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
    ValidJson(b): ValidJson<AddIn>,
) -> R<Json<PartyDto>> {
    if b.items.is_empty() || b.items.len() > MAX_PROGRAMME {
        return Err(fail(StatusCode::BAD_REQUEST, "party.error_invalid_item"));
    }
    let items = b.items.into_iter().map(Item::from).collect();
    let row = add_for(&st, &a, id, items, b.place).await?;
    Ok(Json(dto(&st, &row, a.user.id, true).await?))
}

/// What `POST /programme/items` does for `a`; a sing request calls it as its requester once the song is ready.
pub async fn add_for(
    st: &AppState,
    a: &Authed,
    id: i32,
    items: Vec<Item>,
    place: Where,
) -> R<super::db::Row> {
    let me = a.user.id;
    let mut row = member_row(st, id, me).await?;
    require_open(&row)?;
    let _held = hold(st, id).await;
    row = row_of(st, id).await?;
    let gate = gate_of(st, &row, me).await?;
    let rule = if gate.rotation {
        Rule::Turns { cap: gate.cap }
    } else {
        Rule::At(place)
    };
    edit_held(st, a, &mut row, Edit::Add(items, rule)).await?;
    Ok(row)
}

/// How many upcoming rows `me` added to party `id`.
pub async fn upcoming_by(st: &AppState, id: i32, me: i32) -> sqlx::Result<usize> {
    let (_, rows) = upcoming_rows(st, id).await?;
    Ok(rows.iter().filter(|r| r.added_by == Some(me)).count())
}

/// The playing item (while live) and the items of the programme after its row (all of them before
/// the start), in order.
pub async fn upcoming_items(st: &AppState, party: i32) -> sqlx::Result<(Option<i32>, Vec<i32>)> {
    let (current, rows) = upcoming_rows(st, party).await?;
    let ids = rows.iter().filter_map(|r| r.item.item_id).collect();
    Ok((current.and_then(|c| c.item_id), ids))
}

async fn upcoming_rows(
    st: &AppState,
    party: i32,
) -> sqlx::Result<(Option<Item>, Vec<db::QueueRow>)> {
    let Some(row) = super::db::get(&st.db, party).await? else {
        return Ok((None, vec![]));
    };
    let mut rows = super::db::programme_rows(&st.db, party).await?;
    let current = (row.status == "live").then(|| row.item()).flatten();
    let from = current
        .as_ref()
        .and_then(|c| rows.iter().position(|r| same_row(&r.item, c)))
        .map_or(0, |i| i + 1);
    rows.drain(..from);
    Ok((current, rows))
}

/// The host removes any row but the playing one; a member removes the upcoming rows they added.
#[utoipa::path(delete, path = "/api/parties/{id}/programme/items/{itemId}", responses((status = 200)))]
pub async fn remove_item(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams((id, item_id)): PathParams<(i32, i32)>,
) -> R<Json<PartyDto>> {
    let row = remove_for(&st, &a, id, item_id).await?;
    Ok(Json(dto(&st, &row, a.user.id, true).await?))
}

/// Takes the upcoming row of `item_id` out of party `id` as `a` (the rules of `remove_item`).
pub async fn remove_for(st: &AppState, a: &Authed, id: i32, item_id: i32) -> R<super::db::Row> {
    let me = a.user.id;
    let mut row = member_row(st, id, me).await?;
    require_open(&row)?;
    let _held = hold(st, id).await;
    row = row_of(st, id).await?;
    let rows = db::programme_rows(&st.db, id).await?;
    let at = rows
        .iter()
        .position(|r| r.item.item_id == Some(item_id))
        .ok_or_else(not_found)?;
    let playing = (row.status == "live")
        .then(|| row.item())
        .flatten()
        .and_then(|c| rows.iter().position(|r| same_row(&r.item, &c)));
    if playing == Some(at) {
        return Err(fail(StatusCode::CONFLICT, "party.error_item_playing"));
    }
    if host_of(st, &row) != me && (rows[at].added_by != Some(me) || playing.is_some_and(|p| at < p))
    {
        return Err(fail(StatusCode::FORBIDDEN, "party.error_not_author"));
    }
    let item = rows[at].item.clone();
    edit_held(st, a, &mut row, Edit::Remove(item)).await?;
    Ok(row)
}
