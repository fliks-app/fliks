//! The share caller (`shares.md`): `load` is the one place that decides whether a share is open.
use crate::{
    access::Policy,
    auth_token::{CAST_TTL_SECS, ShareClaims, ShareScope, Signed},
    http::{
        AppError,
        auth::{
            Authed, FileBoundAuthed, RoleRow, StreamAuthed, UserRow, bearer, load_enabled,
            load_session_user, query_token,
        },
    },
    libraries::{self, Visibility, library_ids_of},
    state::AppState,
};
use axum::{
    extract::{FromRef, FromRequestParts},
    http::{StatusCode, request::Parts},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use fliks_domain::acl::{Action, Permissions, Subject};
use sqlx::PgPool;
use std::marker::PhantomData;

/// Life of a share token that is not for Cast, before the share's own expiry cuts it.
const TOKEN_TTL_SECS: u64 = 12 * 3600;

/// The member who opens a member share: `(user id, session id)`.
pub type Member = (i32, i32);

/// An open share, with the rights read at this request.
#[derive(Debug, Clone)]
pub struct Share {
    pub id: i32,
    /// The typed name, else the first title this viewer sees.
    pub name: String,
    pub message: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub max_viewers: i32,
    pub stamp: String,
    pub owner: UserRow,
    /// The owner's policy: its quality limits apply to every guest.
    pub policy: Policy,
    pub member: Option<Member>,
    seen: Seen,
}

/// What `media_visible` takes for the owner's libraries and age limit, and for the member's age limit.
#[derive(Debug, Clone)]
struct Seen {
    libs: Vec<i32>,
    max_age: Option<i16>,
    unrated: bool,
    member_max_age: Option<i16>,
    member_unrated: bool,
}

/// `$1` is the share, `$2..=$6` are `Seen`, `$7` is what is asked about; `m` is its media.
const SEEN: &str = r#"media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)
    AND media_visible(m."libraryId", m.type, m."ageRating", $2, $5, $6)"#;

/// Whether the target `t` of the media `m` has something a share can play (`shares.md` rule 21).
pub(crate) const PLAYABLE: &str = r#"EXISTS (
  SELECT 1 FROM items x
    JOIN item_parts p ON p."itemId" = x.id
    JOIN media_files f ON f.id = p."mediaFileId"
    LEFT JOIN editions xe ON xe.id = x."editionId"
    LEFT JOIN track_details td ON td."itemId" = x.id
   WHERE x."mediaId" = t."mediaId" AND (t."groupId" IS NULL OR x."groupId" = t."groupId")
     AND (t."itemId" IS NULL OR x.id = t."itemId")
     AND CASE m.type::text
           WHEN 'podcast' THEN false
           WHEN 'album' THEN td."itemId" IS NOT NULL AND td."orphanedAt" IS NULL
           WHEN 'book' THEN xe.family = 'audio'
             OR (xe.family = 'text' AND lower(f."relativePath") ~ '\.(epub|pdf|cbz)$')
           ELSE true END)"#;

pub(crate) const NAME_MAX: usize = 120;

/// The name of a share its sender did not name: never stored, as members see different titles.
pub(crate) fn default_name(title: &str) -> String {
    title.chars().take(NAME_MAX).collect()
}

/// The first title of `share` that `seen` admits and can play.
async fn first_title(db: &PgPool, share: i32, s: &Seen) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT m.title FROM share_targets t JOIN media m ON m.id = t."mediaId"
           WHERE t."shareId" = $1 AND {SEEN} AND {PLAYABLE} ORDER BY t.id LIMIT 1"#
    )))
    .bind(share)
    .bind(&s.libs)
    .bind(s.max_age)
    .bind(s.unrated)
    .bind(s.member_max_age)
    .bind(s.member_unrated)
    .fetch_optional(db)
    .await
}

/// The age limit `user` opens a share of `owner` under; `None` when they may open none (rule 9).
fn member_limits(
    user: &UserRow,
    role: Option<&RoleRow>,
    owner: &UserRow,
) -> Option<(Option<i16>, bool)> {
    let perms = Permissions::from(role.map_or(&[][..], |r| &r.permissions), user.is_admin);
    if user.share_disabled || owner.share_disabled || !perms.can(Action::Read, &Subject::Media) {
        return None;
    }
    let limits = policy_of(user, role);
    Some((limits.max_age(), limits.unrated_visible()))
}

impl Share {
    async fn exists(&self, db: &PgPool, from: &str, id: Option<i32>) -> sqlx::Result<bool> {
        let s = &self.seen;
        let q = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM {from} AND {SEEN})"
        )))
        .bind(self.id)
        .bind(&s.libs)
        .bind(s.max_age)
        .bind(s.unrated)
        .bind(s.member_max_age)
        .bind(s.member_unrated);
        match id {
            Some(id) => q.bind(id),
            None => q,
        }
        .fetch_one(db)
        .await
    }

    /// What the owner sees, without the member's age limit.
    pub fn owner_visibility(&self) -> Visibility {
        Visibility {
            libs: self.seen.libs.clone(),
            max_age: self.seen.max_age,
            unrated: self.seen.unrated,
        }
    }

    /// The shared media this viewer sees something playable of, in the order they were picked.
    pub async fn media_ids(&self, db: &PgPool) -> sqlx::Result<Vec<i32>> {
        let s = &self.seen;
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            r#"SELECT m.id FROM share_targets t JOIN media m ON m.id = t."mediaId"
               WHERE t."shareId" = $1 AND {SEEN} AND {PLAYABLE} GROUP BY m.id ORDER BY min(t.id)"#
        )))
        .bind(self.id)
        .bind(&s.libs)
        .bind(s.max_age)
        .bind(s.unrated)
        .bind(s.member_max_age)
        .bind(s.member_unrated)
        .fetch_all(db)
        .await
    }

    /// The items of `media` the share covers; the caller has checked the media is visible.
    pub async fn items_of(&self, db: &PgPool, media: i32) -> sqlx::Result<Vec<i32>> {
        sqlx::query_scalar(
            r#"SELECT id FROM items WHERE "mediaId" = $2 AND share_covers($1, id) ORDER BY id"#,
        )
        .bind(self.id)
        .bind(media)
        .fetch_all(db)
        .await
    }

    pub async fn covers_item(&self, db: &PgPool, item: i32) -> sqlx::Result<bool> {
        self.exists(
            db,
            r#"items i JOIN media m ON m.id = i."mediaId" WHERE i.id = $7 AND share_covers($1, i.id)"#,
            Some(item),
        )
        .await
    }

    /// A file is covered through the items that hold it as a part, never through its media.
    pub async fn covers_file(&self, db: &PgPool, file: i32) -> sqlx::Result<bool> {
        self.exists(
            db,
            r#"item_parts p JOIN items i ON i.id = p."itemId" JOIN media m ON m.id = i."mediaId"
               WHERE p."mediaFileId" = $7 AND share_covers($1, i.id)"#,
            Some(file),
        )
        .await
    }

    /// Whether a target covers the whole of `media`, as a subtitle with no file needs.
    pub async fn covers_whole_media(&self, db: &PgPool, media: i32) -> sqlx::Result<bool> {
        self.exists(
            db,
            r#"share_targets t JOIN media m ON m.id = t."mediaId"
               WHERE t."shareId" = $1 AND t."mediaId" = $7 AND t."groupId" IS NULL AND t."itemId" IS NULL"#,
            Some(media),
        )
        .await
    }

    /// A share token of this share for `guest`, bound to a file when `bound` names one.
    pub fn token(
        &self,
        st: &AppState,
        guest: &str,
        bound: Option<(u32, ShareScope)>,
    ) -> Result<Signed, AppError> {
        let ttl = match bound {
            Some((_, ShareScope::Cast)) => CAST_TTL_SECS,
            _ => TOKEN_TTL_SECS,
        };
        let mut exp = Utc::now().timestamp() + ttl as i64;
        if let Some(end) = self.expires_at {
            exp = exp.min(end.timestamp());
        }
        let token = st.jwt.sign_share(&ShareClaims {
            share: self.id,
            stamp: self.stamp.clone(),
            guest: guest.to_owned(),
            member: self.member.map(|m| m.0),
            sid: self.member.map(|m| m.1),
            mf: bound.map(|b| b.0),
            scope: bound.map(|b| b.1),
            exp,
        })?;
        Ok(Signed { token, exp })
    }
}

/// A new visitor of a share.
pub fn new_guest() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("os rng");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(sqlx::FromRow)]
struct Row {
    owner_id: i32,
    name: Option<String>,
    message: Option<String>,
    link: bool,
    expires_at: Option<DateTime<Utc>>,
    max_viewers: i32,
}

fn policy_of(user: &UserRow, role: Option<&RoleRow>) -> Policy {
    Policy::resolve(&user.limits, role.map(|r| &r.limits), user.unlimited(role))
}

/// The owner, their policy and what they see, while they may still share this way (rule 8).
pub(crate) async fn owner_rights(
    db: &PgPool,
    id: i32,
    link: bool,
) -> sqlx::Result<Option<(UserRow, Policy, Visibility)>> {
    let Some((owner, role)) = load_enabled(db, id).await? else {
        return Ok(None);
    };
    let perms = Permissions::from(
        role.as_ref().map_or(&[][..], |r| &r.permissions),
        owner.is_admin,
    );
    let policy = policy_of(&owner, role.as_ref());
    let allowed = if link {
        policy.share_public()
    } else {
        policy.share_members()
    };
    if !allowed || !perms.can(Action::Read, &Subject::Media) {
        return Ok(None);
    }
    let libs = library_ids_of(db, owner.id, owner.unlimited(role.as_ref())).await?;
    let vis = Visibility::under(libs, &policy);
    Ok(Some((owner, policy, vis)))
}

/// A share as one viewer may use it now.
struct Sight {
    row: Row,
    owner: UserRow,
    policy: Policy,
    seen: Seen,
    title: String,
}

/// `None` when the share shows `reader` (a member; `None` for a link) nothing (`shares.md` rules 8-9).
async fn sight(
    db: &PgPool,
    id: i32,
    stamp: &str,
    reader: Option<(UserRow, Option<RoleRow>)>,
) -> sqlx::Result<Option<Sight>> {
    let Some(row) = sqlx::query_as::<_, Row>(
        r#"SELECT "ownerId" AS owner_id, name, message, token IS NOT NULL AS link,
                  "expiresAt" AS expires_at, "maxViewers" AS max_viewers
           FROM shares
           WHERE id = $1 AND stamp = $2 AND ("expiresAt" IS NULL OR "expiresAt" > now())
             AND ($3::int IS NULL) = (token IS NOT NULL)
             AND ($3::int IS NULL OR EXISTS (
                   SELECT 1 FROM share_members s WHERE s."shareId" = shares.id AND s."userId" = $3))"#,
    )
    .bind(id)
    .bind(stamp)
    .bind(reader.as_ref().map(|r| r.0.id))
    .fetch_optional(db)
    .await?
    else {
        return Ok(None);
    };
    let Some((owner, policy, vis)) = owner_rights(db, row.owner_id, row.link).await? else {
        return Ok(None);
    };
    let (mut member_max_age, mut member_unrated) = (None, true);
    if let Some((user, role)) = &reader {
        let Some(limits) = member_limits(user, role.as_ref(), &owner) else {
            return Ok(None);
        };
        (member_max_age, member_unrated) = limits;
    }
    let seen = Seen {
        libs: vis.libs,
        max_age: vis.max_age,
        unrated: vis.unrated,
        member_max_age,
        member_unrated,
    };
    let Some(title) = first_title(db, id, &seen).await? else {
        return Ok(None);
    };
    Ok(Some(Sight {
        row,
        owner,
        policy,
        seen,
        title,
    }))
}

/// The title `member` would find first in `share`, `None` when they would find nothing.
pub(crate) async fn title_for(
    db: &PgPool,
    share: i32,
    member: i32,
) -> sqlx::Result<Option<String>> {
    let stamp: Option<String> = sqlx::query_scalar("SELECT stamp FROM shares WHERE id = $1")
        .bind(share)
        .fetch_optional(db)
        .await?;
    let (Some(stamp), Some(reader)) = (stamp, load_enabled(db, member).await?) else {
        return Ok(None);
    };
    Ok(sight(db, share, &stamp, Some(reader))
        .await?
        .map(|s| s.title))
}

/// The share `id` as `stamp` and `member` may use it now. Rights are never copied: the owner, the
/// member and the share are read again at every call.
pub async fn load(
    db: &PgPool,
    id: i32,
    stamp: &str,
    member: Option<Member>,
) -> sqlx::Result<Option<Share>> {
    let reader = match member {
        Some((user, sid)) => match load_session_user(db, user, sid, None).await? {
            Some(reader) => Some(reader),
            None => return Ok(None),
        },
        None => None,
    };
    let Some(Sight {
        row,
        owner,
        policy,
        seen,
        title,
    }) = sight(db, id, stamp, reader).await?
    else {
        return Ok(None);
    };
    Ok(Some(Share {
        id,
        name: row.name.unwrap_or_else(|| default_name(&title)),
        message: row.message,
        expires_at: row.expires_at,
        max_viewers: row.max_viewers,
        stamp: stamp.to_owned(),
        owner,
        policy,
        member,
        seen,
    }))
}

/// A request made with a share token.
#[derive(Debug, Clone)]
pub struct ShareViewer {
    pub share: Share,
    pub guest: String,
    /// The one media file the token opens; `None` opens every covered file.
    pub bound_file: Option<u32>,
}

impl ShareViewer {
    /// The playback owner of this visitor (`shares.md` rule 33).
    pub fn owner_key(&self) -> String {
        format!("share-{}-{}", self.share.id, self.guest)
    }
}

/// The visitor of verified share claims, or `None` once their share is closed to them.
pub async fn viewer(db: &PgPool, c: ShareClaims) -> sqlx::Result<Option<ShareViewer>> {
    let member = match (c.member, c.sid) {
        (Some(user), Some(sid)) => Some((user, sid)),
        (None, None) => None,
        _ => return Ok(None),
    };
    Ok(load(db, c.share, &c.stamp, member)
        .await?
        .map(|share| ShareViewer {
            share,
            guest: c.guest,
            bound_file: c.mf,
        }))
}

/// Who plays or reads: an account, or a visitor of a share. A share is never asked for a `Visibility`.
#[derive(Debug, Clone)]
pub enum Viewer {
    User(Box<Authed>),
    Share(Box<ShareViewer>),
}

impl Viewer {
    /// The account, for what only an account has: resume, history, saved version, account session.
    pub fn user(&self) -> Option<&Authed> {
        match self {
            Self::User(a) => Some(a),
            Self::Share(_) => None,
        }
    }

    pub fn share(&self) -> Option<&ShareViewer> {
        match self {
            Self::User(_) => None,
            Self::Share(s) => Some(s),
        }
    }

    /// The limits in force: the account's, or the share owner's.
    pub fn policy(&self) -> Policy {
        match self {
            Self::User(a) => a.policy(),
            Self::Share(s) => s.share.policy.clone(),
        }
    }

    /// The playback owner the engine limits and revokes by.
    pub fn owner_key(&self) -> String {
        match self {
            Self::User(a) => a.user.id.to_string(),
            Self::Share(s) => s.owner_key(),
        }
    }

    /// 404 unless the viewer may play or read `item`.
    pub async fn check_item(&self, db: &PgPool, item: i32) -> Result<(), AppError> {
        let ok = match self {
            Self::User(a) => {
                let vis = libraries::visibility(db, a.as_ref()).await?;
                libraries::acl::items_open(db, &[item], &vis).await?
            }
            Self::Share(s) => s.share.covers_item(db, item).await?,
        };
        ok.then_some(())
            .ok_or_else(|| AppError::not_found(format!("Item #{item} not found")))
    }

    /// 404 unless the viewer may play or read the media file `file`.
    pub async fn check_file(&self, db: &PgPool, file: i32) -> Result<(), AppError> {
        match self {
            Self::User(a) => {
                let vis = libraries::visibility(db, a.as_ref()).await?;
                libraries::assert_file_accessible(db, file, &vis).await
            }
            Self::Share(s) => (s.bound_file.is_none_or(|b| i64::from(b) == i64::from(file))
                && s.share.covers_file(db, file).await?)
                .then_some(())
                .ok_or_else(|| AppError::not_found(format!("MediaFile #{file} not found"))),
        }
    }
}

/// An account extractor that a share may stand in for.
pub trait AccountAuth {
    /// Whether the route checks the file of a file-bound credential.
    const CHECKS_BOUND_FILE: bool = false;
    fn account(self) -> (Authed, Option<u32>);
}

impl AccountAuth for Authed {
    fn account(self) -> (Authed, Option<u32>) {
        (self, None)
    }
}

impl AccountAuth for StreamAuthed {
    fn account(self) -> (Authed, Option<u32>) {
        (self.0, None)
    }
}

impl AccountAuth for FileBoundAuthed {
    const CHECKS_BOUND_FILE: bool = true;
    fn account(self) -> (Authed, Option<u32>) {
        (self.auth, self.bound_file)
    }
}

/// `U` on a route that also takes a file-bound share token and checks its file itself.
pub struct ChecksFile<U>(U);

impl<U: AccountAuth> AccountAuth for ChecksFile<U> {
    const CHECKS_BOUND_FILE: bool = true;
    fn account(self) -> (Authed, Option<u32>) {
        self.0.account()
    }
}

impl<S, U> FromRequestParts<S> for ChecksFile<U>
where
    S: Send + Sync,
    U: FromRequestParts<S, Rejection = AppError>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        U::from_request_parts(parts, state).await.map(Self)
    }
}

/// The account `U` takes, or a share token, which then decides alone (`shares.md` rules 12-14).
#[derive(Debug, Clone)]
pub struct OrShare<U> {
    pub viewer: Viewer,
    /// The one media file the credential opens; the route compares it with what the request touches.
    pub bound_file: Option<u32>,
    account: PhantomData<fn() -> U>,
}

impl<U> OrShare<U> {
    /// 401 when the credential is bound to another file than the one the request touches.
    pub fn covers(&self, file: i64) -> Result<(), AppError> {
        match self.bound_file {
            Some(b) if i64::from(b) != file => Err(unauthorized()),
            _ => Ok(()),
        }
    }
}

/// A share token, not bound to a file: the routes of `/api/share` that mint or list.
#[derive(Debug, Clone)]
pub struct ShareAuthed(pub Box<ShareViewer>);

/// A share token, file-bound or not: the route compares `bound_file` with what it touches.
#[derive(Debug, Clone)]
pub struct AnyShare(pub Box<ShareViewer>);

impl<S: Send + Sync> FromRequestParts<S> for AnyShare
where
    AppState: FromRef<S>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        share_viewer(parts, &AppState::from_ref(state))
            .await?
            .map(|v| Self(Box::new(v)))
            .ok_or_else(unauthorized)
    }
}

fn unauthorized() -> AppError {
    AppError::bare(StatusCode::UNAUTHORIZED)
}

/// Whether a token is meant as a share token, read before any check so a bad one never falls back.
pub(crate) fn is_share(token: &str) -> bool {
    token
        .split('.')
        .nth(1)
        .and_then(|p| URL_SAFE_NO_PAD.decode(p).ok())
        .and_then(|p| serde_json::from_slice::<serde_json::Value>(&p).ok())
        .is_some_and(|v| v.get("share").is_some())
}

/// `None` when the request carries no share token; a share token in a cookie is never read.
async fn share_viewer(parts: &Parts, st: &AppState) -> Result<Option<ShareViewer>, AppError> {
    let (token, in_query) = match bearer(&parts.headers).filter(|t| is_share(t)) {
        Some(t) => (t.to_owned(), false),
        None => match query_token(parts).filter(|t| is_share(t)) {
            Some(t) => (t, true),
            None => return Ok(None),
        },
    };
    let claims = st
        .jwt
        .verify_share(&token)
        .filter(|c| !in_query || c.mf.is_some())
        .ok_or_else(unauthorized)?;
    viewer(&st.db, claims)
        .await?
        .map(Some)
        .ok_or_else(unauthorized)
}

impl<S: Send + Sync> FromRequestParts<S> for ShareAuthed
where
    AppState: FromRef<S>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        share_viewer(parts, &AppState::from_ref(state))
            .await?
            .filter(|v| v.bound_file.is_none())
            .map(|v| Self(Box::new(v)))
            .ok_or_else(unauthorized)
    }
}

impl<S, U> FromRequestParts<S> for OrShare<U>
where
    S: Send + Sync,
    AppState: FromRef<S>,
    U: AccountAuth + FromRequestParts<S, Rejection = AppError>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, AppError> {
        let (viewer, bound_file) = match share_viewer(parts, &AppState::from_ref(state)).await? {
            Some(v) => {
                if v.bound_file.is_some() && !U::CHECKS_BOUND_FILE {
                    return Err(unauthorized());
                }
                let bound = v.bound_file;
                (Viewer::Share(Box::new(v)), bound)
            }
            None => {
                let (a, bound) = U::from_request_parts(parts, state).await?.account();
                (Viewer::User(Box::new(a)), bound)
            }
        };
        Ok(Self {
            viewer,
            bound_file,
            account: PhantomData,
        })
    }
}
