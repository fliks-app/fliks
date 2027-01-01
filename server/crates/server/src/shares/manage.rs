//! The owner's routes: list, create, edit, renew, delete (`shares.md`, "Managing shares").
use crate::{
    access::share::{NAME_MAX, PLAYABLE, default_name, owner_rights, title_for},
    auth::hash_password,
    events::SseEvent,
    http::{
        AppError,
        auth::{Authed, SessionAuthed},
        json::present,
        public_base,
        validate::{PathParams, ValidJson},
    },
    images::paths::new_token,
    libraries::{Visibility, visibility},
    settings,
    shares::play::revoke_share,
    social::{assert_targets, fk_missing, likes::like_key, require_reachable},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, patch, post},
};
use chrono::{DateTime, Duration, Utc};
use fliks_domain::{
    acl::{Action, Subject},
    js::iso,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use utoipa::OpenApi;

const MESSAGE_MAX: usize = 500;
const TARGETS_MAX: usize = 200;
const MEMBERS_MAX: usize = 50;
const VIEWERS: std::ops::RangeInclusive<i32> = 1..=20;
const VIEWERS_DEFAULT: i32 = 2;
/// Per owner: it bounds both lists, which are not paged.
const SHARES_MAX: i64 = 200;
const PASSWORD_MIN: usize = 8;
/// bcrypt reads no further.
const PASSWORD_MAX_BYTES: usize = 72;

#[derive(OpenApi)]
#[openapi(paths(list, create, edit, renew_link, remove))]
pub struct Doc;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/shares", get(list).post(create))
        .route("/api/shares/{id}", patch(edit).delete(remove))
        .route("/api/shares/{id}/renew-link", post(renew_link))
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    #[sqlx(rename = "mediaId")]
    media_id: i32,
    #[sqlx(rename = "groupId")]
    #[serde(skip_serializing_if = "Option::is_none")]
    group_id: Option<i32>,
    #[sqlx(rename = "itemId")]
    #[serde(skip_serializing_if = "Option::is_none")]
    item_id: Option<i32>,
}

impl Target {
    pub(super) fn media_id(&self) -> i32 {
        self.media_id
    }

    /// The title, season or episode a like names.
    pub(super) fn like_key(&self) -> String {
        like_key(self.media_id, self.group_id, self.item_id)
    }
}

/// The three columns of `targets`, for `unnest`.
fn columns(targets: &[Target]) -> (Vec<i32>, Vec<Option<i32>>, Vec<Option<i32>>) {
    (
        targets.iter().map(|t| t.media_id).collect(),
        targets.iter().map(|t| t.group_id).collect(),
        targets.iter().map(|t| t.item_id).collect(),
    )
}

/// A target as its owner or a member reads it.
#[derive(sqlx::FromRow)]
pub(super) struct Shown {
    pub share_id: i32,
    #[sqlx(flatten)]
    pub target: Target,
    title: String,
    kind: String,
    poster: Option<String>,
    subtitle: Option<String>,
    /// `vis` sees the media and the target has something to play.
    pub available: bool,
}

impl Shown {
    pub fn json(&self) -> Value {
        let mut v = json!(self.target);
        v["title"] = json!(self.title);
        v["subtitle"] = json!(self.subtitle);
        v["posterUrl"] = json!(self.poster);
        v["type"] = json!(self.kind);
        v
    }
}

/// The targets of `shares` in the order they were picked.
pub(super) async fn shown(
    db: &PgPool,
    shares: &[i32],
    vis: &Visibility,
) -> sqlx::Result<Vec<Shown>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT t."shareId" AS share_id, t."mediaId", t."groupId", t."itemId", m.title,
             m.type::text AS kind, image_url(m."posterUrl") AS poster,
             CASE
               WHEN g.id IS NOT NULL THEN 'S' || g."number"
               WHEN ig.id IS NOT NULL THEN
                 'S' || ig."number" || 'E' || i."number" || COALESCE(' · ' || NULLIF(i.title, ''), '')
               WHEN i.id IS NOT NULL THEN
                 COALESCE('#' || NULLIF(ci.label, ''), NULLIF(i.title, ''), upper(e.format))
             END AS subtitle,
             media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4) AND {PLAYABLE} AS available
           FROM share_targets t
           JOIN media m ON m.id = t."mediaId"
           LEFT JOIN item_groups g ON g.id = t."groupId"
           LEFT JOIN items i ON i.id = t."itemId"
           LEFT JOIN item_groups ig ON ig.id = i."groupId"
           LEFT JOIN editions e ON e.id = i."editionId"
           LEFT JOIN comic_issues ci ON ci."itemId" = i.id
           WHERE t."shareId" = ANY($1)
           ORDER BY t.id"#
    )))
    .bind(shares)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(db)
    .await
}

/// The link settings (rule 19): each is checked against what a write sends.
struct LinkRules {
    password_required: bool,
    max_days: Option<i64>,
}

async fn link_rules(db: &PgPool) -> sqlx::Result<LinkRules> {
    let required = settings::text(db, "shares.link_password_required").await?;
    let days = settings::text(db, "shares.link_max_days").await?;
    Ok(LinkRules {
        password_required: required.as_deref() == Some("true"),
        max_days: days.and_then(|d| d.trim().parse().ok()),
    })
}

impl LinkRules {
    fn password(&self, locked: bool) -> Result<(), AppError> {
        if self.password_required && !locked {
            return Err(AppError::bad_request("A password is required")
                .keyed("share.password_needed", json!({})));
        }
        Ok(())
    }

    fn life(&self, expires_at: Option<DateTime<Utc>>) -> Result<(), AppError> {
        let Some(days) = self.max_days else {
            return Ok(());
        };
        // An hour of slack for the clock of the client that computed the date.
        let last = Utc::now() + Duration::days(days) + Duration::hours(1);
        if expires_at.is_none_or(|e| e > last) {
            return Err(
                AppError::bad_request(format!("A link expires in {days} days at most"))
                    .keyed("share.expiry_too_long", json!({ "days": days })),
            );
        }
        Ok(())
    }
}

fn check_right(a: &Authed, link: bool) -> Result<(), AppError> {
    a.require(Action::Read, Subject::Media)?;
    let policy = a.policy();
    let allowed = if link {
        policy.share_public()
    } else {
        policy.share_members() && !a.user.share_disabled
    };
    allowed
        .then_some(())
        .ok_or_else(|| AppError::coded(StatusCode::FORBIDDEN, "share_not_allowed", json!({})))
}

fn bad(message: &str) -> AppError {
    AppError::bad_request(message)
}

/// `raw` trimmed, `None` when empty.
fn text(raw: Option<&str>, max: usize, field: &str) -> Result<Option<String>, AppError> {
    let t = raw.map(str::trim).filter(|t| !t.is_empty());
    if t.is_some_and(|t| t.contains('\0')) {
        return Err(bad(&format!("{field}: no NUL character")));
    }
    if t.is_some_and(|t| t.chars().count() > max) {
        return Err(bad(&format!("{field}: {max} characters at most")));
    }
    Ok(t.map(str::to_owned))
}

fn check_viewers(n: Option<i32>) -> Result<(), AppError> {
    n.is_none_or(|n| VIEWERS.contains(&n))
        .then_some(())
        .ok_or_else(|| bad("maxViewers: 1 to 20"))
}

fn check_expiry(at: Option<DateTime<Utc>>) -> Result<(), AppError> {
    at.is_none_or(|e| e > Utc::now())
        .then_some(())
        .ok_or_else(|| bad("expiresAt must be in the future"))
}

async fn hashed(password: String) -> Result<String, AppError> {
    if password.chars().count() < PASSWORD_MIN || password.len() > PASSWORD_MAX_BYTES {
        return Err(bad("password: 8 characters to 72 bytes"));
    }
    hash_password(password).await
}

/// Each new target is seen by `a` and playable.
async fn check_targets(st: &AppState, a: &Authed, new: &[Target]) -> Result<(), AppError> {
    let vis = visibility(&st.db, a).await?;
    for t in new {
        if t.group_id.is_some() && t.item_id.is_some() {
            return Err(bad("A target takes groupId or itemId, not both"));
        }
        assert_targets(&st.db, &vis, t.media_id, t.group_id, t.item_id).await?;
    }
    let (media, groups, items) = columns(new);
    let unplayable: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT t.n FROM unnest($1::int[], $2::int[], $3::int[])
             WITH ORDINALITY t("mediaId", "groupId", "itemId", n)
           JOIN media m ON m.id = t."mediaId"
           WHERE NOT {PLAYABLE} ORDER BY t.n"#
    )))
    .bind(media)
    .bind(groups)
    .bind(items)
    .fetch_all(&st.db)
    .await?;
    if !unplayable.is_empty() {
        let targets: Vec<Target> = unplayable
            .iter()
            .filter_map(|n| new.get(usize::try_from(n - 1).ok()?))
            .copied()
            .collect();
        return Err(AppError::coded(
            StatusCode::BAD_REQUEST,
            "share_nothing_to_play",
            json!({ "targets": targets }),
        ));
    }
    Ok(())
}

async fn check_members(st: &AppState, a: &Authed, new: &[i32]) -> Result<(), AppError> {
    for &id in new {
        if id == a.user.id {
            return Err(bad("Cannot share with yourself"));
        }
        require_reachable(&st.db, a, id).await?;
    }
    Ok(())
}

fn check_count(len: usize, max: usize, field: &str) -> Result<(), AppError> {
    (1..=max)
        .contains(&len)
        .then_some(())
        .ok_or_else(|| bad(&format!("{field}: 1 to {max}")))
}

/// A repeated id would be told as many times.
fn unique(mut ids: Vec<i32>) -> Vec<i32> {
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// SSE and push to each new member who can be shown something, naming the first title they may see.
async fn notify(st: &AppState, from: &Authed, share: i32, members: &[i32]) -> Result<(), AppError> {
    if members.is_empty() {
        return Ok(());
    }
    let avatar = st
        .image_keys
        .ring()
        .await
        .wrap_opt(from.user.avatar.as_deref());
    for &to in members {
        let title = title_for(&st.db, share, to).await?;
        if let Some(title) = title {
            st.hub.emit_to_user(
                to,
                SseEvent::SocialShareReceived {
                    user_id: from.user.id.into(),
                    username: from.user.username.clone(),
                    avatar: avatar.clone(),
                    share_id: share.into(),
                    title,
                },
            );
        }
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i32,
    owner_id: i32,
    owner_name: String,
    owner_avatar: Option<String>,
    name: Option<String>,
    message: Option<String>,
    token: Option<String>,
    locked: bool,
    expires_at: Option<DateTime<Utc>>,
    max_viewers: i32,
    opens: i32,
    last_opened_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

/// The shares of `owner` (everyone's without one, then with no `url`), newest first.
async fn views(
    st: &AppState,
    owner: Option<i32>,
    id: Option<i32>,
    link_base: Option<&str>,
) -> Result<Vec<Value>, AppError> {
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT s.id, s."ownerId" AS owner_id, u.username AS owner_name,
             image_url(u.avatar) AS owner_avatar, s.name, s.message, s.token,
             s."passwordHash" IS NOT NULL AS locked, s."expiresAt" AS expires_at,
             s."maxViewers" AS max_viewers, s.opens, s."lastOpenedAt" AS last_opened_at,
             s."createdAt" AS created_at
           FROM shares s JOIN users u ON u.id = s."ownerId"
           WHERE ($1::int IS NULL OR s."ownerId" = $1) AND ($2::int IS NULL OR s.id = $2)
           ORDER BY s."createdAt" DESC, s.id DESC"#,
    )
    .bind(owner)
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let ids: Vec<i32> = rows.iter().map(|r| r.id).collect();
    let mut members: HashMap<i32, Vec<Value>> = HashMap::new();
    let listed: Vec<(i32, i32, String, Option<String>)> = sqlx::query_as(
        r#"SELECT sm."shareId", u.id, u.username, image_url(u.avatar)
           FROM share_members sm JOIN users u ON u.id = sm."userId"
           WHERE sm."shareId" = ANY($1) ORDER BY lower(u.username), u.id"#,
    )
    .bind(&ids)
    .fetch_all(&st.db)
    .await?;
    for (share, id, username, avatar) in listed {
        let user = json!({ "id": id, "username": username, "avatar": avatar });
        members.entry(share).or_default().push(user);
    }
    // What a share gives depends on its owner's rights now, per kind.
    let mut by_rights: HashMap<(i32, bool), Vec<i32>> = HashMap::new();
    for r in &rows {
        by_rights
            .entry((r.owner_id, r.token.is_some()))
            .or_default()
            .push(r.id);
    }
    let mut targets: HashMap<i32, Vec<Shown>> = HashMap::new();
    let mut suspended: HashMap<(i32, bool), bool> = HashMap::new();
    for ((user, link), shares) in by_rights {
        let rights = owner_rights(&st.db, user, link).await?;
        suspended.insert(
            (user, link),
            rights
                .as_ref()
                .is_none_or(|(o, ..)| !link && o.share_disabled),
        );
        // Without the right nothing is visible, and the titles are still listed.
        let vis = rights.map_or_else(
            || Visibility {
                libs: vec![],
                max_age: None,
                unrated: false,
            },
            |(.., vis)| vis,
        );
        for t in shown(&st.db, &shares, &vis).await? {
            targets.entry(t.share_id).or_default().push(t);
        }
    }
    Ok(rows
        .into_iter()
        .map(|r| {
            let link = r.token.is_some();
            let shown = targets.remove(&r.id).unwrap_or_default();
            let members = members.remove(&r.id).unwrap_or_default();
            let nobody = !link && members.is_empty();
            let state = if r.expires_at.is_some_and(|e| e <= Utc::now()) {
                "expired"
            } else if nobody || suspended[&(r.owner_id, link)] || !shown.iter().any(|t| t.available)
            {
                "suspended"
            } else {
                "active"
            };
            let url = link_base
                .zip(r.token.as_deref())
                .map(|(base, token)| format!("{base}/share#{token}"));
            let name = r.name.unwrap_or_else(|| {
                let first = shown.iter().find(|t| t.available).or(shown.first());
                first.map_or_else(String::new, |t| default_name(&t.title))
            });
            let targets: Vec<Value> = shown
                .iter()
                .map(|t| {
                    let mut v = t.json();
                    v["available"] = json!(t.available);
                    v
                })
                .collect();
            let mut v = json!({
                "id": r.id,
                "kind": if link { "link" } else { "members" },
                "name": name,
                "message": r.message.filter(|_| owner.is_some()),
                "targets": targets,
                "members": members,
                "url": url,
                "hasPassword": r.locked,
                "expiresAt": r.expires_at.map(iso),
                "maxViewers": r.max_viewers,
                "opens": r.opens,
                "lastOpenedAt": r.last_opened_at.map(iso),
                "createdAt": iso(r.created_at),
                "state": state,
            });
            if owner.is_none() {
                v["owner"] = json!({
                    "id": r.owner_id,
                    "username": r.owner_name,
                    "avatar": r.owner_avatar,
                });
            }
            v
        })
        .collect())
}

/// The share `id` of its owner, as the write routes answer it.
async fn own_view(
    st: &AppState,
    headers: &HeaderMap,
    owner: i32,
    id: i32,
) -> Result<Value, AppError> {
    let base = public_base(st, headers).await;
    views(st, Some(owner), Some(id), Some(&base))
        .await?
        .pop()
        .ok_or_else(not_found)
}

fn not_found() -> AppError {
    AppError::not_found("Share not found")
}

/// A link only a device of the same network reaches.
fn local(base: &str) -> bool {
    url::Url::parse(base).is_ok_and(|u| crate::queue::node::private_host(&u))
}

#[utoipa::path(get, path = "/api/shares", responses((status = 200)))]
async fn list(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    headers: HeaderMap,
    Query(q): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, AppError> {
    let all = crate::http::param(&q, "all") == Some("true");
    if all {
        a.require(Action::Manage, Subject::Share)?;
    }
    let base = public_base(&st, &headers).await;
    let owner = (!all).then_some(a.user.id);
    let items = views(&st, owner, None, (!all).then_some(base.as_str())).await?;
    let rules = link_rules(&st.db).await?;
    Ok(Json(json!({
        "items": items,
        "options": {
            "linkPasswordRequired": rules.password_required,
            "linkMaxDays": rules.max_days,
            "linkBaseUrl": base,
            "linkBaseLocal": local(&base),
        },
    })))
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Link,
    Members,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Create {
    kind: Kind,
    name: Option<String>,
    message: Option<String>,
    targets: Vec<Target>,
    member_ids: Option<Vec<i32>>,
    password: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    max_viewers: Option<i32>,
}

#[utoipa::path(post, path = "/api/shares", responses((status = 201)))]
async fn create(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    headers: HeaderMap,
    ValidJson(dto): ValidJson<Create>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let link = dto.kind == Kind::Link;
    check_right(&a, link)?;
    let name = text(dto.name.as_deref(), NAME_MAX, "name")?;
    let message = text(dto.message.as_deref(), MESSAGE_MAX, "message")?;
    check_viewers(dto.max_viewers)?;
    check_expiry(dto.expires_at)?;
    check_count(dto.targets.len(), TARGETS_MAX, "targets")?;
    let members = match (link, dto.member_ids) {
        (true, None) => vec![],
        (true, Some(_)) => return Err(bad("memberIds is for a member share")),
        (false, ids) => {
            let ids = unique(ids.unwrap_or_default());
            check_count(ids.len(), MEMBERS_MAX, "memberIds")?;
            ids
        }
    };
    if !link && dto.password.is_some() {
        return Err(bad("password is for a link"));
    }
    if link {
        let rules = link_rules(&st.db).await?;
        rules.password(dto.password.is_some())?;
        rules.life(dto.expires_at)?;
    }
    check_members(&st, &a, &members).await?;
    check_targets(&st, &a, &dto.targets).await?;
    let hash = match dto.password {
        Some(p) => Some(hashed(p).await?),
        None => None,
    };
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('shares:' || $1::text))")
        .bind(a.user.id)
        .execute(&mut *tx)
        .await?;
    let owned: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM shares WHERE "ownerId" = $1"#)
        .bind(a.user.id)
        .fetch_one(&mut *tx)
        .await?;
    if owned >= SHARES_MAX {
        return Err(
            AppError::bad_request(format!("{SHARES_MAX} shares at most"))
                .keyed("share.too_many", json!({ "max": SHARES_MAX })),
        );
    }
    let id: i32 = sqlx::query_scalar(
        r#"INSERT INTO shares ("ownerId", name, message, token, "passwordHash", stamp, "expiresAt", "maxViewers")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id"#,
    )
    .bind(a.user.id)
    .bind(name)
    .bind(message)
    .bind(link.then(new_token))
    .bind(hash)
    .bind(new_token())
    .bind(dto.expires_at)
    .bind(dto.max_viewers.unwrap_or(VIEWERS_DEFAULT))
    .fetch_one(&mut *tx)
    .await?;
    add_targets(&mut tx, id, &dto.targets).await?;
    add_members(&mut tx, id, &members).await?;
    tx.commit().await?;
    if let Err(e) = notify(&st, &a, id, &members).await {
        tracing::warn!("share {id}: members not told: {}", e.text());
    }
    let view = own_view(&st, &headers, a.user.id, id).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

async fn add_targets(
    c: &mut sqlx::PgConnection,
    share: i32,
    targets: &[Target],
) -> Result<(), AppError> {
    let (media, groups, items) = columns(targets);
    sqlx::query(
        r#"INSERT INTO share_targets ("shareId", "mediaId", "groupId", "itemId")
           SELECT $1, t.m, t.g, t.i FROM unnest($2::int[], $3::int[], $4::int[]) WITH ORDINALITY t(m, g, i, n)
           ORDER BY t.n
           ON CONFLICT DO NOTHING"#,
    )
    .bind(share)
    .bind(media)
    .bind(groups)
    .bind(items)
    .execute(c)
    .await
    .map_err(fk_missing)?;
    Ok(())
}

async fn add_members(
    c: &mut sqlx::PgConnection,
    share: i32,
    members: &[i32],
) -> Result<(), AppError> {
    sqlx::query(
        r#"INSERT INTO share_members ("shareId", "userId") SELECT $1, unnest($2::int[])
           ON CONFLICT DO NOTHING"#,
    )
    .bind(share)
    .bind(members)
    .execute(c)
    .await
    .map_err(fk_missing)?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Edit {
    #[serde(default, deserialize_with = "present")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    message: Option<Option<String>>,
    targets: Option<Vec<Target>>,
    member_ids: Option<Vec<i32>>,
    #[serde(default, deserialize_with = "present")]
    password: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    expires_at: Option<Option<DateTime<Utc>>>,
    max_viewers: Option<i32>,
}

#[utoipa::path(patch, path = "/api/shares/{id}", responses((status = 200)))]
async fn edit(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    headers: HeaderMap,
    PathParams(id): PathParams<i32>,
    ValidJson(dto): ValidJson<Edit>,
) -> Result<Json<Value>, AppError> {
    // Asked first: nobody else's id costs a password hash or a lock.
    let mine: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM shares WHERE id = $1 AND "ownerId" = $2)"#,
    )
    .bind(id)
    .bind(a.user.id)
    .fetch_one(&st.db)
    .await?;
    if !mine {
        return Err(not_found());
    }
    let name = match &dto.name {
        Some(n) => Some(text(n.as_deref(), NAME_MAX, "name")?),
        None => None,
    };
    let message = match &dto.message {
        Some(m) => Some(text(m.as_deref(), MESSAGE_MAX, "message")?),
        None => None,
    };
    check_viewers(dto.max_viewers)?;
    if let Some(e) = dto.expires_at {
        check_expiry(e)?;
    }
    let hash = match dto.password.clone().flatten() {
        Some(p) => Some(hashed(p).await?),
        None => None,
    };
    let rules = link_rules(&st.db).await?;

    // Held before the row lock, so waiting edits hold no database connection.
    let room = st.rooms.lock(id).await;
    let mut tx = st.db.begin().await?;
    let current: Option<(bool, bool, Option<DateTime<Utc>>)> = sqlx::query_as(
        r#"SELECT token IS NOT NULL, "passwordHash" IS NOT NULL, "expiresAt"
           FROM shares WHERE id = $1 AND "ownerId" = $2 FOR UPDATE"#,
    )
    .bind(id)
    .bind(a.user.id)
    .fetch_optional(&mut *tx)
    .await?;
    let (link, locked, expires_at) = current.ok_or_else(not_found)?;
    check_right(&a, link)?;
    if link && dto.member_ids.is_some() {
        return Err(bad("memberIds is for a member share"));
    }
    if !link && dto.password.is_some() {
        return Err(bad("password is for a link"));
    }
    // Only what the edit sends is checked: what stays grants nothing new.
    if link {
        if let Some(p) = &dto.password {
            rules.password(p.is_some())?;
        }
        if let Some(e) = dto.expires_at {
            rules.life(e)?;
        }
    }
    let member_ids = dto.member_ids.map(unique);
    let new_members = match &member_ids {
        Some(ids) => {
            check_count(ids.len(), MEMBERS_MAX, "memberIds")?;
            let old: Vec<i32> =
                sqlx::query_scalar(r#"SELECT "userId" FROM share_members WHERE "shareId" = $1"#)
                    .bind(id)
                    .fetch_all(&mut *tx)
                    .await?;
            let new: Vec<i32> = ids.iter().copied().filter(|i| !old.contains(i)).collect();
            check_members(&st, &a, &new).await?;
            new
        }
        None => vec![],
    };
    let password_changes = dto.password.as_ref().is_some_and(|p| p.is_some() || locked);
    let mut narrowed = password_changes
        || dto
            .expires_at
            .flatten()
            .is_some_and(|u| expires_at.is_none_or(|old| u < old));
    sqlx::query(
        r#"UPDATE shares SET name = CASE WHEN $10 THEN $2 ELSE name END,
             message = CASE WHEN $3 THEN $4 ELSE message END,
             "maxViewers" = COALESCE($5, "maxViewers"),
             "expiresAt" = CASE WHEN $11 THEN $6 ELSE "expiresAt" END,
             "passwordHash" = CASE WHEN $7 THEN $8 ELSE "passwordHash" END,
             stamp = COALESCE($9, stamp)
           WHERE id = $1"#,
    )
    .bind(id)
    .bind(name.clone().flatten())
    .bind(message.is_some())
    .bind(message.flatten())
    .bind(dto.max_viewers)
    .bind(dto.expires_at.flatten())
    .bind(password_changes)
    .bind(hash)
    .bind(password_changes.then(new_token))
    .bind(name.is_some())
    .bind(dto.expires_at.is_some())
    .execute(&mut *tx)
    .await?;
    if let Some(targets) = &dto.targets {
        check_count(targets.len(), TARGETS_MAX, "targets")?;
        let old: Vec<Target> = sqlx::query_as(
            r#"SELECT "mediaId", "groupId", "itemId" FROM share_targets WHERE "shareId" = $1"#,
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        let new: Vec<Target> = targets
            .iter()
            .copied()
            .filter(|t| !old.contains(t))
            .collect();
        check_targets(&st, &a, &new).await?;
        narrowed |= old.iter().any(|t| !targets.contains(t));
        // Written again so that the rows follow the order sent.
        sqlx::query(r#"DELETE FROM share_targets WHERE "shareId" = $1"#)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        add_targets(&mut tx, id, targets).await?;
    }
    if let Some(ids) = &member_ids {
        let removed = sqlx::query(
            r#"DELETE FROM share_members WHERE "shareId" = $1 AND "userId" <> ALL($2)"#,
        )
        .bind(id)
        .bind(ids)
        .execute(&mut *tx)
        .await?;
        narrowed |= removed.rows_affected() > 0;
        add_members(&mut tx, id, ids).await?;
    }
    tx.commit().await?;
    // The revoke takes the same lock.
    drop(room);
    if narrowed {
        revoke_share(&st, id).await;
    }
    if let Err(e) = notify(&st, &a, id, &new_members).await {
        tracing::warn!("share {id}: members not told: {}", e.text());
    }
    own_view(&st, &headers, a.user.id, id).await.map(Json)
}

#[utoipa::path(post, path = "/api/shares/{id}/renew-link", responses((status = 200)))]
async fn renew_link(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    headers: HeaderMap,
    PathParams(id): PathParams<i32>,
) -> Result<Json<Value>, AppError> {
    let expires_at: Option<Option<DateTime<Utc>>> = sqlx::query_scalar(
        r#"SELECT "expiresAt" FROM shares
           WHERE id = $1 AND "ownerId" = $2 AND token IS NOT NULL"#,
    )
    .bind(id)
    .bind(a.user.id)
    .fetch_optional(&st.db)
    .await?;
    let expires_at = expires_at.ok_or_else(not_found)?;
    link_rules(&st.db).await?.life(expires_at)?;
    sqlx::query("UPDATE shares SET token = $2, stamp = $3 WHERE id = $1")
        .bind(id)
        .bind(new_token())
        .bind(new_token())
        .execute(&st.db)
        .await?;
    revoke_share(&st, id).await;
    own_view(&st, &headers, a.user.id, id).await.map(Json)
}

#[utoipa::path(delete, path = "/api/shares/{id}", responses((status = 204)))]
async fn remove(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i32>,
) -> Result<StatusCode, AppError> {
    let anyone = a.perms.can(Action::Manage, &Subject::Share);
    let gone = sqlx::query(r#"DELETE FROM shares WHERE id = $1 AND ("ownerId" = $2 OR $3)"#)
        .bind(id)
        .bind(a.user.id)
        .bind(anyone)
        .execute(&st.db)
        .await?;
    if gone.rows_affected() == 0 {
        return Err(not_found());
    }
    revoke_share(&st, id).await;
    Ok(StatusCode::NO_CONTENT)
}
