use super::{
    db::{self, PublicUser, not_found},
    dto::{CreateUser, MAX_HOME_ZONES, UpdateUser},
};
use crate::{
    http::{
        AppError,
        auth::{Authed, HomeZone, UserRow, load_users},
        validate::{PathParams, ValidJson, int_param},
    },
    images::{keys::Ring, paths::Target, upload},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{ConnectInfo, FromRequest, Multipart, Request, State, multipart::MultipartRejection},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
};
use fliks_domain::{
    acl::{Action, Subject},
    media::kind::MediaKind,
};
use serde_json::Value;
use sqlx::{PgPool, types::Json as Jsonb};
use std::net::SocketAddr;

const AVATAR_DIR: &str = "users";
const MSG_ROLE_ASSIGN: &str = "Only users with roles.manage permission can assign a role";
const MSG_ROLE_CHANGE: &str = "Only users with roles.manage permission can change a role";
const MSG_MANAGED: &str =
    "Only users with users.manage permission can change role or enabled status";
const MSG_LIMITS: &str = "Only users with users.manage permission can change limits";
const MSG_LIBRARIES: &str = "Only users with users.manage permission can change library access";

pub fn router() -> Router<AppState> {
    let avatar = post(set_avatar)
        .delete(clear_avatar)
        .layer(upload::body_limit());
    Router::new()
        .route("/api/users", get(list).post(create))
        .route("/api/users/me/avatar", avatar)
        .route("/api/users/{id}", get(get_one).put(update).delete(remove))
        .route("/api/users/{id}/stats", get(stats))
        .route("/api/users/{id}/sessions", delete(revoke_sessions))
}

fn forbidden() -> AppError {
    AppError::bare(StatusCode::FORBIDDEN)
}

/// Canonical integer on the raw segment, parsed after the policy check.
async fn body<T: serde::de::DeserializeOwned>(req: Request) -> Result<T, AppError> {
    let ValidJson(dto) = ValidJson::<T>::from_request(req, &()).await?;
    Ok(dto)
}

/// Engine revoke is fire-and-forget (rule 26).
fn revoke_in_background(st: &AppState, id: i32) {
    let engine = st.engine.clone();
    tokio::spawn(async move { engine.revoke_owner(id).await });
}

fn key_avatar(ring: &Ring, u: &mut PublicUser) {
    u.user.avatar = ring.wrap_opt(u.user.avatar.as_deref());
}

async fn public(st: &AppState, id: i32) -> Result<Json<PublicUser>, AppError> {
    let mut u = db::find_one(&st.db, id)
        .await?
        .ok_or_else(|| not_found(id))?;
    key_avatar(&*st.image_keys.ring().await, &mut u);
    Ok(Json(u))
}

#[utoipa::path(get, path = "/api/users", responses((status = 200)))]
pub async fn list(
    State(st): State<AppState>,
    a: Authed,
) -> Result<Json<Vec<PublicUser>>, AppError> {
    a.require(Action::Manage, Subject::User)?;
    let mut users = db::list(&st.db).await?;
    let ring = st.image_keys.ring().await;
    users.iter_mut().for_each(|u| key_avatar(&ring, u));
    Ok(Json(users))
}

#[utoipa::path(post, path = "/api/users", responses((status = 201)))]
pub async fn create(
    State(st): State<AppState>,
    a: Authed,
    req: Request,
) -> Result<(StatusCode, Json<PublicUser>), AppError> {
    a.require(Action::Manage, Subject::User)?;
    let dto: CreateUser = body(req).await?;
    dto.validate()?;
    let mut tx = st.db.begin().await?;
    if db::username_taken(&mut tx, &dto.username, None).await? {
        return Err(db::taken_error());
    }
    if dto.role_id.is_some() && !a.perms.can(Action::Manage, &Subject::Role) {
        return Err(AppError::forbidden(MSG_ROLE_ASSIGN));
    }
    if dto.is_admin == Some(true) && !a.user.is_admin {
        return Err(forbidden());
    }
    let password_hash = match dto.password {
        Some(p) => Some(crate::auth::hash_password(p).await?),
        None => None,
    };
    let id = db::create_user(
        &mut tx,
        db::NewUser {
            username: dto.username,
            email: dto.email.flatten(),
            password_hash,
            role_id: dto.role_id.flatten(),
            is_admin: dto.is_admin.unwrap_or(false),
            enabled: dto.enabled.unwrap_or(true),
            library_ids: dto.library_ids,
        },
    )
    .await?;
    tx.commit().await?;
    st.hub.invalidate_scopes();
    Ok((StatusCode::CREATED, public(&st, id).await?))
}

#[utoipa::path(get, path = "/api/users/{id}", responses((status = 200)))]
pub async fn get_one(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<String>,
) -> Result<Json<PublicUser>, AppError> {
    a.require(Action::Read, Subject::User)?;
    let id = int_param(&id)?;
    if a.user.id != id && !a.perms.can(Action::Manage, &Subject::User) {
        return Err(forbidden());
    }
    public(&st, id).await
}

#[utoipa::path(put, path = "/api/users/{id}", responses((status = 200)))]
pub async fn update(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<String>,
    req: Request,
) -> Result<Json<PublicUser>, AppError> {
    a.require(Action::Update, Subject::User)?;
    let id = int_param(&id)?;
    let headers = req.headers().clone();
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0);
    let dto: UpdateUser = body(req).await?;
    dto.validate()?;
    let is_self = a.user.id == id;
    let email_changed = |old: &Option<String>| dto.email.as_ref().is_some_and(|e| e != old);
    // A reset link goes to the e-mail, so moving it is as sensitive as the password.
    if is_self && (dto.password.is_some() || email_changed(&a.user.email)) {
        check_current_password(&st, &a, dto.current_password.as_deref(), &headers, peer).await?;
    }

    let mut tx = st.db.begin().await?;
    let target: UserRow = db::lock_user(&mut tx, id)
        .await?
        .ok_or_else(|| not_found(id))?;
    authorize_update(&a, &dto, &target)?;
    let role_changing = dto.role_id.is_some_and(|r| r != target.role_id);
    let admin_changing = dto.is_admin.is_some_and(|v| v != target.is_admin);
    let enabled_changing = dto.enabled.is_some_and(|v| v != target.enabled);
    let new_enabled = dto.enabled.unwrap_or(target.enabled);
    let new_admin = dto.is_admin.unwrap_or(target.is_admin);
    if target.is_admin
        && target.enabled
        && !(new_enabled && new_admin)
        && db::is_last_enabled_admin(&mut tx, id).await?
    {
        return Err(AppError::conflict("Cannot remove the last enabled admin"));
    }
    if let Some(name) = dto.username.as_ref().filter(|n| **n != target.username)
        && db::username_taken(&mut tx, name, Some(id)).await?
    {
        return Err(db::taken_error());
    }

    let mut t = target.clone();
    let password_changed = dto.password.is_some();
    if password_changed && is_self {
        t.require_password_change = false;
    }
    let hashed = match dto.password.clone() {
        Some(p) => Some(crate::auth::hash_password(p).await?),
        None => None,
    };
    merge_fields(&mut t, &dto);
    save_user(&mut tx, id, &t, hashed.as_deref()).await?;
    if password_changed || email_changed(&target.email) {
        crate::auth::forget_reset(&mut tx, id).await?;
    }
    for kind in MediaKind::ALL {
        if let Some(limit) = dto.quota_limit(kind) {
            db::set_quota(&mut tx, id, kind, limit).await?;
        }
    }
    if dto.share_disabled == Some(true) && !target.share_disabled {
        crate::social::leave_social(&mut tx, id).await?;
    }
    if let Some(limits) = &dto.limits {
        limits.apply(&mut tx, "users", id).await?;
    }
    let access = db::Access {
        library_ids: dto.library_ids.clone(),
        ..Default::default()
    };
    db::apply_access(&mut tx, id, access).await?;
    tx.commit().await?;
    st.hub.invalidate_scopes();

    if role_changing || enabled_changing {
        st.hub.drop_connections_for_user(id);
    }
    if password_changed {
        let keep = a.session.filter(|_| is_self);
        db::revoke_other_sessions(&st.db, id, keep).await?;
        signed_out(&st, id, keep.is_none());
    }
    if dto.enabled == Some(false) {
        st.push.spawn_sweep(&st);
    }
    if dto.enabled == Some(false) || role_changing || admin_changing || dto.library_ids.is_some() {
        revoke_in_background(&st, id);
        crate::livetv::session::revoke_lost_access(&st).await;
    }
    public(&st, id).await
}

/// What follows `revoke_other_sessions`: live connections and pushes end, and the streams when no session is kept.
pub(crate) fn signed_out(st: &AppState, id: i32, everywhere: bool) {
    st.hub.drop_connections_for_user(id);
    if everywhere {
        revoke_in_background(st, id);
    }
    st.push.spawn_sweep(st);
}

/// Longest age of a session's login for an account without a password to prove it is still the owner.
const RECENT_LOGIN_MINUTES: i64 = 5;

/// Step-up for a sensitive change of the caller's own account: the current password, or for an account
/// without one a session signed in by password or SSO (not refreshed, not paired) within
/// `RECENT_LOGIN_MINUTES`. Wrong guesses count in the login throttle under the username.
pub(crate) async fn check_current_password(
    st: &AppState,
    a: &Authed,
    given: Option<&str>,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
) -> Result<(), AppError> {
    let Some(stored) = sqlx::query_scalar!(
        r#"SELECT "passwordHash" FROM users WHERE id = $1"#,
        a.user.id
    )
    .fetch_optional(&st.db)
    .await?
    .flatten() else {
        let recent = match a.session {
            Some(sid) => {
                sqlx::query_scalar!(
                    r#"SELECT "createdAt" > now() - make_interval(mins => $2::int) AS "recent!"
                       FROM sessions WHERE id = $1 AND method IN ('password', 'oidc', 'passkey')"#,
                    sid,
                    RECENT_LOGIN_MINUTES as i32
                )
                .fetch_optional(&st.db)
                .await?
                    == Some(true)
            }
            None => false,
        };
        return if recent {
            Ok(())
        } else {
            Err(AppError::forbidden("account.recent_sign_in_required"))
        };
    };
    // A missing field is a client that does not know the rule yet, not a guess: it must not count.
    let Some(given) = given else {
        return Err(AppError::bad_request("Current password is incorrect"));
    };
    let ip = crate::http::client_ip(st, headers, peer.as_ref()).await;
    if !st.login_throttle.attempt(ip, &a.user.username) {
        return Err(AppError::with_message(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many failed login attempts, try again later",
        ));
    }
    let given = given.to_owned();
    let ok = tokio::task::spawn_blocking(move || bcrypt::verify(given, &stored))
        .await
        .map_err(|_| AppError::internal("Internal server error"))?
        .unwrap_or(false);
    if !ok {
        return Err(AppError::bad_request("Current password is incorrect"));
    }
    st.login_throttle.clear(ip, &a.user.username);
    Ok(())
}

/// `DELETE /api/users/{id}/sessions`: signs the user out of every device.
#[utoipa::path(delete, path = "/api/users/{id}/sessions", responses((status = 204)))]
pub async fn revoke_sessions(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<String>,
) -> Result<StatusCode, AppError> {
    a.require(Action::Manage, Subject::User)?;
    let id = int_param(&id)?;
    let (target, _) = load_users(&st.db, Some(id), false)
        .await?
        .pop()
        .ok_or_else(|| not_found(id))?;
    if target.is_admin && !a.user.is_admin {
        return Err(forbidden());
    }
    db::revoke_other_sessions(&st.db, id, None).await?;
    signed_out(&st, id, true);
    Ok(StatusCode::NO_CONTENT)
}

/// Who may change what on `target`, before any write.
fn authorize_update(a: &Authed, dto: &UpdateUser, target: &UserRow) -> Result<(), AppError> {
    let is_self = a.user.id == target.id;
    let is_manager = a.perms.can(Action::Manage, &Subject::User);
    let is_admin = a.user.is_admin;
    if !is_self && !is_manager {
        return Err(forbidden());
    }
    if target.is_admin && !is_admin {
        return Err(forbidden());
    }
    let role_changing = dto.role_id.is_some_and(|r| r != target.role_id);
    let admin_changing = dto.is_admin.is_some_and(|v| v != target.is_admin);
    if !is_manager && dto.has_managed_field() {
        return Err(AppError::forbidden(MSG_MANAGED));
    }
    if role_changing && !a.perms.can(Action::Manage, &Subject::Role) {
        return Err(AppError::forbidden(MSG_ROLE_CHANGE));
    }
    if admin_changing && !is_admin {
        return Err(forbidden());
    }
    let quota_sent = dto.quota_period_days.is_some()
        || MediaKind::ALL.iter().any(|k| dto.quota_limit(*k).is_some());
    if !is_manager && quota_sent {
        return Err(forbidden());
    }
    if !is_manager && dto.library_ids.is_some() {
        return Err(AppError::forbidden(MSG_LIBRARIES));
    }
    if !is_manager && dto.limits.is_some() {
        return Err(AppError::forbidden(MSG_LIMITS));
    }
    Ok(())
}

fn merge_fields(t: &mut UserRow, dto: &UpdateUser) {
    macro_rules! set {
        ($($f:ident),*) => { $( if let Some(v) = dto.$f.clone() { t.$f = v; } )* };
    }
    set!(
        username,
        email,
        role_id,
        is_admin,
        enabled,
        require_password_change,
        quota_period_days,
        profile_visibility,
        share_tastes,
        share_recommendations,
        share_watch_history,
        share_likes,
        share_stats,
        share_disabled,
        hide_spoilers,
        edl_enabled,
        edl_auto_skip_commercials,
        spoiler_hide_stills,
        spoiler_hide_overviews,
        spoiler_hide_titles,
        session_sync,
        whats_new_enabled
    );
    if let Some(kinds) = dto.session_kinds.clone() {
        t.session_kinds = kinds.map(|ks| {
            let mut out: Vec<String> = vec![];
            for k in ks.iter().map(|k| k.as_str().to_owned()) {
                if !out.contains(&k) {
                    out.push(k);
                }
            }
            out
        });
    }
    if let Some(muted) = dto.push_muted.clone() {
        let mut out: Vec<String> = vec![];
        for c in muted {
            if !out.contains(&c) {
                out.push(c);
            }
        }
        t.push_muted = out;
    }
    if let Some(v) = dto.whats_new_seen.clone() {
        t.whats_new_seen = Some(v);
    }
    if let Some(v) = dto.library_order.clone() {
        t.library_order = Jsonb(v);
    }
    if let Some(v) = dto.hidden_library_ids.clone() {
        t.hidden_library_ids = Jsonb(v);
    }
    if let Some(v) = dto.home_layout.clone() {
        let stored = t.home_layout.take().map(|l| l.0).unwrap_or_default();
        t.home_layout = v.map(|sent| Jsonb(merge_home(stored, sent)));
    }
}

/// The layout a device sent, plus the stored zones it does not know, each kept after the zone it followed.
fn merge_home(stored: Vec<HomeZone>, sent: Vec<HomeZone>) -> Vec<HomeZone> {
    let mut out: Vec<HomeZone> = vec![];
    for z in sent {
        if !out.iter().any(|o| o.key == z.key) {
            out.push(z);
        }
    }
    let mut at = 0;
    for z in stored {
        match out.iter().position(|o| o.key == z.key) {
            Some(i) => at = i + 1,
            None if out.len() < MAX_HOME_ZONES => {
                out.insert(at, z);
                at += 1;
            }
            None => {}
        }
    }
    out
}

async fn save_user(
    tx: &mut sqlx::PgConnection,
    id: i32,
    t: &UserRow,
    hashed: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"UPDATE users SET "username" = $2, "email" = $3,
        "passwordHash" = COALESCE($4, "passwordHash"), "roleId" = $5, "isAdmin" = $6, "enabled" = $7,
        "requirePasswordChange" = $8, "quotaPeriodDays" = $9, "libraryOrder" = $10,
        "hiddenLibraryIds" = $11, "profileVisibility" = $12::text::users_profilevisibility_enum,
        "shareTastes" = $13, "shareRecommendations" = $14, "shareWatchHistory" = $15,
        "shareLikes" = $16, "shareStats" = $17, "shareDisabled" = $18, "hideSpoilers" = $19,
        "edlEnabled" = $20, "edlAutoSkipCommercials" = $21, "spoilerHideStills" = $22,
        "spoilerHideOverviews" = $23, "spoilerHideTitles" = $24,
        "sessionSync" = $25, "sessionKinds" = $26, "whatsNewEnabled" = $27,
        "whatsNewSeen" = $28, "pushMuted" = $29, "homeLayout" = $30,
        "updatedAt" = now() WHERE "id" = $1"#,
        id,
        &t.username,
        t.email.as_deref(),
        hashed,
        t.role_id,
        t.is_admin,
        t.enabled,
        t.require_password_change,
        t.quota_period_days,
        &t.library_order as _,
        &t.hidden_library_ids as _,
        &t.profile_visibility,
        t.share_tastes,
        t.share_recommendations,
        t.share_watch_history,
        t.share_likes,
        t.share_stats,
        t.share_disabled,
        t.hide_spoilers,
        t.edl_enabled,
        t.edl_auto_skip_commercials,
        t.spoiler_hide_stills,
        t.spoiler_hide_overviews,
        t.spoiler_hide_titles,
        t.session_sync,
        t.session_kinds.as_deref(),
        t.whats_new_enabled,
        t.whats_new_seen.as_deref(),
        &t.push_muted,
        t.home_layout.as_ref() as _
    )
        .execute(&mut *tx)
        .await?;
    Ok(())
}

#[utoipa::path(delete, path = "/api/users/{id}", responses((status = 200)))]
pub async fn remove(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<String>,
) -> Result<(), AppError> {
    a.require(Action::Manage, Subject::User)?;
    let id = int_param(&id)?;
    let edit = crate::livetv::editing(&st).await;
    let mut tx = st.db.begin().await?;
    let target = db::lock_user(&mut tx, id)
        .await?
        .ok_or_else(|| not_found(id))?;
    if target.is_admin && !a.user.is_admin {
        return Err(forbidden());
    }
    if target.is_admin && target.enabled && db::is_last_enabled_admin(&mut tx, id).await? {
        return Err(AppError::conflict("Cannot remove the last enabled admin"));
    }
    crate::party::end_owned(&st, id).await?;
    let covers = crate::party::owned_uploads(&st.db, id).await?;
    st.push.forget_user(&st, id).await;
    crate::livetv::forget_user(&mut tx, id).await?;
    sqlx::query!("DELETE FROM users WHERE id = $1", id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    drop(edit);
    for party in covers {
        upload::remove(crate::party::COVER_DIR, party).await;
    }
    st.hub.drop_connections_for_user(id);
    revoke_in_background(&st, id);
    crate::livetv::session::revoke_lost_access(&st).await;
    Ok(())
}

#[utoipa::path(get, path = "/api/users/{id}/stats", responses((status = 200)))]
pub async fn stats(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<String>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Manage, Subject::User)?;
    let id = int_param(&id)?;
    crate::social::user_stats(&st.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| not_found(id))
}

async fn set_avatar_url(db: &PgPool, id: i32, url: Option<String>) -> Result<(), AppError> {
    let done = sqlx::query!(
        r#"UPDATE users SET avatar = $1, "updatedAt" = now() WHERE id = $2"#,
        url,
        id
    )
    .execute(db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(not_found(id));
    }
    Ok(())
}

#[utoipa::path(post, path = "/api/users/me/avatar", responses((status = 201)))]
pub async fn set_avatar(
    State(st): State<AppState>,
    a: Authed,
    multipart: Result<Multipart, MultipartRejection>,
) -> Result<(StatusCode, Json<PublicUser>), AppError> {
    let bytes = upload::read_jpeg(multipart, "Avatar").await?;
    let id = a.user.id;
    upload::write(AVATAR_DIR, id, &bytes).await?;
    let version = chrono::Utc::now().timestamp_millis();
    set_avatar_url(
        &st.db,
        id,
        Some(format!("{}?v={version}", Target::user(id).api_path())),
    )
    .await?;
    Ok((StatusCode::CREATED, public(&st, id).await?))
}

#[utoipa::path(delete, path = "/api/users/me/avatar", responses((status = 200)))]
pub async fn clear_avatar(
    State(st): State<AppState>,
    a: Authed,
) -> Result<Json<PublicUser>, AppError> {
    let id = a.user.id;
    set_avatar_url(&st.db, id, None).await?;
    upload::remove(AVATAR_DIR, id).await;
    public(&st, id).await
}

#[cfg(test)]
mod tests {
    /// 4.x verifies only `$2a$`/`$2b$` hashes, so `$2b$` must keep being written.
    #[tokio::test]
    async fn bcrypt_matches_v4() {
        let h = crate::auth::hash_password("pass".into()).await.unwrap();
        assert!(h.starts_with("$2b$12$") && bcrypt::verify("pass", &h).unwrap());
        let v4_hash = "$2b$12$uz0IJTjIwyn42EOSchUXwuIceXfuXd3h0I9fNbV7SQKT4VkmTuZly";
        assert!(bcrypt::verify("nest-pass", v4_hash).unwrap());
        assert!(bcrypt::verify("nest-pass", &v4_hash.replace("$2b$", "$2a$")).unwrap());
    }
}
