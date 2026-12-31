//! Queries of the `requests`, `request_comments` and `auto_approval_rules` tables (`requests.md` SQL section).
use super::TitleKey;
use crate::http::AppError;
use crate::libraries::Visibility;
use crate::media::external_ids;
use fliks_domain::{
    external_id::Namespace,
    media::{kind::MediaKind, wants::WantSpec},
};
use serde_json::Value;
use sqlx::{PgConnection, PgExecutor, PgPool, types::Json};

pub const ACTIVE: [&str; 4] = ["pending", "approved", "processing", "available"];
pub const IN_FLIGHT: [&str; 3] = ["pending", "approved", "processing"];

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

/// The columns the rules read; relation ids are the FK columns.
#[derive(Debug, Clone)]
pub struct Req {
    pub id: i32,
    pub user_id: i32,
    pub media_type: MediaKind,
    pub kind: String,
    pub provider: Namespace,
    pub external_id: String,
    pub title: String,
    pub status: String,
    pub seasons: Option<Json<Vec<i64>>>,
    pub quality_profile_id: Option<i32>,
    pub language_profile_id: Option<i32>,
    pub library_id: Option<i32>,
    pub folder_id: Option<i32>,
    pub media_id: Option<i32>,
    pub wants: Option<Json<Vec<WantSpec>>>,
    /// The recording ids an album request is scoped to; `None` is the whole album.
    pub recordings: Option<Vec<String>>,
    /// The requester's "follow new seasons" choice; `None` derives it (rule 33).
    pub monitor_new_seasons: Option<bool>,
    /// The series request a volume request belongs to.
    pub parent_id: Option<i32>,
}

/// `Req` as the database returns it, before `media_type` is decoded.
struct RawReq {
    id: i32,
    user_id: i32,
    media_type: String,
    kind: String,
    provider: String,
    external_id: String,
    title: String,
    status: String,
    seasons: Option<Json<Vec<i64>>>,
    quality_profile_id: Option<i32>,
    language_profile_id: Option<i32>,
    library_id: Option<i32>,
    folder_id: Option<i32>,
    media_id: Option<i32>,
    wants: Option<Json<Vec<WantSpec>>>,
    recordings: Option<Vec<String>>,
    monitor_new_seasons: Option<bool>,
    parent_id: Option<i32>,
}

impl TryFrom<RawReq> for Req {
    type Error = sqlx::Error;

    fn try_from(r: RawReq) -> sqlx::Result<Self> {
        Ok(Self {
            id: r.id,
            user_id: r.user_id,
            media_type: crate::db::kind(&r.media_type)?,
            kind: r.kind,
            provider: Namespace::parse(&r.provider).ok_or_else(|| {
                sqlx::Error::Decode(format!("unknown provider {}", r.provider).into())
            })?,
            external_id: r.external_id,
            title: r.title,
            status: r.status,
            seasons: r.seasons,
            quality_profile_id: r.quality_profile_id,
            language_profile_id: r.language_profile_id,
            library_id: r.library_id,
            folder_id: r.folder_id,
            media_id: r.media_id,
            wants: r.wants,
            recordings: r.recordings,
            monitor_new_seasons: r.monitor_new_seasons,
            parent_id: r.parent_id,
        })
    }
}

impl Req {
    pub fn key(&self) -> TitleKey {
        TitleKey {
            media_type: self.media_type,
            provider: self.provider,
            external_id: self.external_id.clone(),
        }
    }

    /// `seasonScopeOf`: `None` covers everything (null or empty `seasons`).
    pub fn scope(&self) -> Option<&[i64]> {
        self.seasons
            .as_ref()
            .map(|s| s.0.as_slice())
            .filter(|s| !s.is_empty())
    }
}

pub async fn find(db: impl PgExecutor<'_>, id: i32) -> sqlx::Result<Option<Req>> {
    sqlx::query_as!(
        RawReq,
        r#"SELECT id, "userId" AS user_id, "mediaType" AS "media_type!", kind::text AS "kind!",
        provider, "externalId" AS external_id, title, status::text AS "status!", seasons AS "seasons: Json<Vec<i64>>",
        "qualityProfileId" AS quality_profile_id, "languageProfileId" AS language_profile_id,
        "libraryId" AS library_id, "folderId" AS folder_id, "mediaId" AS media_id,
        wants AS "wants: Json<Vec<WantSpec>>", recordings, "monitorNewSeasons" AS monitor_new_seasons, "parentId" AS parent_id
        FROM requests WHERE id = $1"#,
        id
    )
    .fetch_optional(db)
    .await?
    .map(Req::try_from)
    .transpose()
}

/// Active ADD rows of a title, oldest first (the guard, `title-state` and the series profile lock).
pub async fn active_adds(db: impl PgExecutor<'_>, t: &TitleKey) -> sqlx::Result<Vec<Req>> {
    sqlx::query_as!(
        RawReq,
        r#"SELECT id, "userId" AS user_id, "mediaType" AS "media_type!", kind::text AS "kind!",
        provider, "externalId" AS external_id, title, status::text AS "status!", seasons AS "seasons: Json<Vec<i64>>",
        "qualityProfileId" AS quality_profile_id, "languageProfileId" AS language_profile_id,
        "libraryId" AS library_id, "folderId" AS folder_id, "mediaId" AS media_id,
        wants AS "wants: Json<Vec<WantSpec>>", recordings, "monitorNewSeasons" AS monitor_new_seasons, "parentId" AS parent_id
        FROM requests
        WHERE "mediaType" = $1 AND provider = $2 AND "externalId" = $3 AND kind = 'add'
        AND "namespaceGeneration" IS NOT DISTINCT FROM
            (SELECT generation FROM provider_namespaces WHERE name = $2)
        AND status::text = ANY($4) ORDER BY "createdAt" ASC, id ASC"#,
        t.media_type.as_str(),
        t.provider.as_str(),
        t.external_id,
        &strs(&ACTIVE)
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(Req::try_from)
    .collect()
}

/// Whether an add request still waiting or importing is linked to `media`, whatever key it names.
pub async fn active_on_media(db: impl PgExecutor<'_>, media: i32) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM requests WHERE "mediaId" = $1 AND kind = 'add'
        AND status::text = ANY('{pending,approved,processing}')) AS "e!""#,
        media
    )
    .fetch_one(db)
    .await
}

/// The caller's volume requests of a series that are live: `approved`, `processing` or `available`.
pub async fn live_volumes(
    db: impl PgExecutor<'_>,
    user: i32,
    series: &TitleKey,
) -> sqlx::Result<i64> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM requests c JOIN requests p ON p.id = c."parentId"
        WHERE p."userId" = $1 AND p."mediaType" = $2 AND p.provider = $3 AND p."externalId" = $4
        AND p.kind = 'add' AND c.status::text = ANY('{approved,processing,available}')"#,
        user,
        series.media_type.as_str(),
        series.provider.as_str(),
        series.external_id
    )
    .fetch_one(db)
    .await
}

pub async fn pending_delete_exists(db: &PgPool, t: &TitleKey) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM requests WHERE "mediaType" = $1 AND provider = $2
        AND "externalId" = $3 AND kind = 'delete' AND status = 'pending'
        AND "namespaceGeneration" IS NOT DISTINCT FROM
            (SELECT generation FROM provider_namespaces WHERE name = $2)) AS "e!""#,
        t.media_type.as_str(),
        t.provider.as_str(),
        t.external_id
    )
    .fetch_one(db)
    .await
}

/// `createdAt` of the ADD requests of a user and type that still count against the quota (rule 13), oldest first.
pub async fn quota_window(
    db: impl PgExecutor<'_>,
    user_id: i32,
    media_type: MediaKind,
    since: chrono::DateTime<chrono::Utc>,
) -> sqlx::Result<Vec<chrono::DateTime<chrono::Utc>>> {
    sqlx::query_scalar(
        r#"SELECT "createdAt" FROM requests WHERE "userId" = $1 AND "mediaType" = $2
        AND kind = 'add' AND status IN ('pending', 'approved') AND "createdAt" >= $3 AND "parentId" IS NULL
        ORDER BY "createdAt""#,
    )
    .bind(user_id)
    .bind(media_type.as_str())
    .bind(since)
    .fetch_all(db)
    .await
}

/// First key of the quota advisory lock; the second is the user id.
const QUOTA_LOCK_NS: i32 = 0x7271_7574;

/// Serialises one user's quota check and insert until the transaction ends, so concurrent creates cannot pass together.
pub async fn lock_user_quota(tx: &mut PgConnection, user_id: i32) -> sqlx::Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock($1, $2)")
        .bind(QUOTA_LOCK_NS)
        .bind(user_id)
        .execute(tx)
        .await?;
    Ok(())
}

/// True when every want has an edition of its family (in its language when it names one) holding a part.
pub async fn wants_covered(db: &PgPool, media_id: i32, wants: &[WantSpec]) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        r#"SELECT NOT EXISTS (
          SELECT 1 FROM jsonb_to_recordset($2) AS w(family text, language text)
          WHERE NOT EXISTS (SELECT 1 FROM editions e JOIN items i ON i."editionId" = e.id
            JOIN item_parts ip ON ip."itemId" = i.id
            WHERE e."mediaId" = $1 AND e.family = w.family
              AND (w.language IS NULL OR e.language = w.language)))"#,
    )
    .bind(media_id)
    .bind(Json(wants))
    .fetch_one(db)
    .await
}

/// A library media row as the request rules see it.
#[derive(Debug, Clone)]
pub struct MediaRow {
    pub id: i32,
    pub media_type: MediaKind,
    pub library_id: Option<i32>,
    pub quality_profile_id: Option<i32>,
    pub language_profile_id: Option<i32>,
    pub poster_url: Option<String>,
    pub fanart_url: Option<String>,
}

/// `MediaRow` as the database returns it, before `media_type` is decoded.
struct RawMediaRow {
    id: i32,
    media_type: String,
    library_id: Option<i32>,
    quality_profile_id: Option<i32>,
    language_profile_id: Option<i32>,
    poster_url: Option<String>,
    fanart_url: Option<String>,
}

impl TryFrom<RawMediaRow> for MediaRow {
    type Error = sqlx::Error;

    fn try_from(r: RawMediaRow) -> sqlx::Result<Self> {
        Ok(Self {
            id: r.id,
            media_type: crate::db::kind(&r.media_type)?,
            library_id: r.library_id,
            quality_profile_id: r.quality_profile_id,
            language_profile_id: r.language_profile_id,
            poster_url: r.poster_url,
            fanart_url: r.fanart_url,
        })
    }
}

pub async fn media_by_id(db: impl PgExecutor<'_>, id: i32) -> sqlx::Result<Option<MediaRow>> {
    sqlx::query_as!(
        RawMediaRow,
        r#"SELECT m.id, m.type AS "media_type!", m."libraryId" AS library_id,
        w."qualityProfileId" AS quality_profile_id, m."languageProfileId" AS language_profile_id,
        m."posterUrl" AS poster_url, m."fanartUrl" AS fanart_url FROM media m
        LEFT JOIN wants w ON w."mediaId" = m.id AND w.family = 'video' WHERE m.id = $1"#,
        id
    )
    .fetch_optional(db)
    .await?
    .map(MediaRow::try_from)
    .transpose()
}

/// Albums are held by release id while a request names a release or a release group.
fn is_music_album(t: &TitleKey) -> bool {
    t.media_type == MediaKind::Album && t.provider == Namespace::MUSICBRAINZ
}

/// The library media holding the title (rule 8); 409 when a non-unique id names several.
pub async fn media_by_ref(db: &PgPool, t: &TitleKey) -> Result<Option<MediaRow>, AppError> {
    if t.media_type == MediaKind::Book {
        let held = crate::metadata::books::held(db, t.provider, &t.external_id, &[], None).await?;
        return match held {
            Some(h) => Ok(media_by_id(db, h.media).await?),
            None => Ok(None),
        };
    }
    media_by_ref_on(&mut *db.acquire().await?, t).await
}

pub async fn media_by_ref_on(
    db: &mut PgConnection,
    t: &TitleKey,
) -> Result<Option<MediaRow>, AppError> {
    if is_music_album(t) {
        let held =
            crate::metadata::music::aliases::sole_album_named(&mut *db, &t.external_id).await?;
        return match held {
            Some(id) => Ok(media_by_id(&mut *db, id).await?),
            None => Ok(None),
        };
    }
    let held: Vec<i32> = sqlx::query_scalar(
        r#"SELECT "mediaId" FROM media_external_ids
           WHERE kind = $1 AND provider = $2 AND value = $3 ORDER BY "mediaId" LIMIT 2"#,
    )
    .bind(t.media_type.as_str())
    .bind(t.provider.as_str())
    .bind(&t.external_id)
    .fetch_all(&mut *db)
    .await?;
    match held.as_slice() {
        [] => Ok(None),
        [id] => Ok(media_by_id(&mut *db, *id).await?),
        _ => Err(AppError::conflict(
            "This title id names several titles in the library",
        )),
    }
}

/// The title's own key and the other ids of the one library media holding it, so a title is one key.
pub async fn title_keys(db: &mut PgConnection, t: &TitleKey) -> sqlx::Result<Vec<TitleKey>> {
    let mut keys = vec![t.clone()];
    if super::is_work(t.media_type) && !is_music_album(t) {
        return Ok(keys);
    }
    let kind = t.media_type;
    let holder = match is_music_album(t) {
        true => crate::metadata::music::aliases::sole_album_named(&mut *db, &t.external_id).await?,
        false => external_ids::holder(&mut *db, kind, t.provider, &t.external_id).await?,
    };
    let Some(id) = holder else {
        return Ok(keys);
    };
    if is_music_album(t) {
        let group: Option<String> = sqlx::query_scalar(
            r#"SELECT "releaseGroupMbid"::text FROM album_details WHERE "mediaId" = $1"#,
        )
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .flatten();
        let release: Option<String> = sqlx::query_scalar(
            r#"SELECT value FROM media_external_ids
                WHERE "mediaId" = $1 AND kind = 'album' AND provider = 'musicbrainz'"#,
        )
        .bind(id)
        .fetch_optional(&mut *db)
        .await?;
        for external_id in group.into_iter().chain(release) {
            let k = TitleKey {
                external_id,
                ..t.clone()
            };
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    for e in external_ids::refs(&mut *db, id).await? {
        let Some(provider) = Namespace::parse(&e.provider)
            .filter(|p| p.core().is_none() || *p == Namespace::TMDB || *p == Namespace::TVDB)
        else {
            continue;
        };
        let k = TitleKey {
            media_type: kind,
            provider,
            external_id: e.value,
        };
        if !keys.contains(&k)
            && external_ids::holder(&mut *db, kind, provider, &k.external_id).await? == Some(id)
        {
            keys.push(k);
        }
    }
    Ok(keys)
}

/// `active_adds` of every key of one title, oldest first.
pub async fn active_adds_of(db: &mut PgConnection, keys: &[TitleKey]) -> sqlx::Result<Vec<Req>> {
    let mut all = vec![];
    for k in keys {
        all.extend(active_adds(&mut *db, k).await?);
    }
    all.sort_by_key(|r| r.id);
    Ok(all)
}

/// Libraries accepting `media_type`, by name, limited to `ids` when given (`findAccepting`).
pub async fn libraries_accepting(
    db: &PgPool,
    media_type: MediaKind,
    ids: Option<&[i32]>,
) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar!(
        r#"SELECT id AS "id!" FROM libraries
        WHERE ($2::int[] IS NULL OR id = ANY($2)) AND "mediaTypes" ? $1
        ORDER BY name ASC, id ASC"#,
        media_type.as_str(),
        ids
    )
    .fetch_all(db)
    .await
}

pub async fn library_exists(db: &PgPool, id: i32) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM libraries WHERE id = $1) AS "e!""#,
        id
    )
    .fetch_one(db)
    .await
}

/// The name of library `id` when its `mediaTypes` lacks `kind`.
pub async fn library_refusing(
    db: &PgPool,
    id: i32,
    kind: MediaKind,
) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar(r#"SELECT name FROM libraries WHERE id = $1 AND NOT "mediaTypes" ? $2"#)
        .bind(id)
        .bind(kind.as_str())
        .fetch_optional(db)
        .await
}

fn lock_name(t: &TitleKey) -> String {
    format!("requests:{}:{}:{}", t.media_type, t.provider, t.external_id)
}

/// Serialises the duplicate check and the insert of one title's ADD requests until the transaction ends.
pub async fn lock_title(tx: &mut PgConnection, t: &TitleKey) -> sqlx::Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(lock_name(t))
        .execute(tx)
        .await?;
    Ok(())
}

/// `lock_title` of several titles, taken in the order of the `hashtext` value so two callers cannot deadlock.
pub async fn lock_titles(tx: &mut PgConnection, titles: &[TitleKey]) -> sqlx::Result<()> {
    let names: Vec<String> = titles.iter().map(lock_name).collect();
    let keys: Vec<i32> = sqlx::query_scalar(
        "SELECT DISTINCT hashtext(n) AS k FROM unnest($1::text[]) AS n ORDER BY k",
    )
    .bind(&names)
    .fetch_all(&mut *tx)
    .await?;
    for k in keys {
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(i64::from(k))
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

pub struct New<'a> {
    pub user_id: i32,
    pub kind: &'a str,
    pub title_key: &'a TitleKey,
    pub title: &'a str,
    pub seasons: Option<&'a [i64]>,
    pub status: &'a str,
    pub approved_by: Option<i32>,
    pub quality_profile_id: Option<i32>,
    pub language_profile_id: Option<i32>,
    pub library_id: Option<i32>,
    pub folder_id: Option<i32>,
    pub media_id: Option<i32>,
    pub poster_url: Option<&'a str>,
    pub fanart_url: Option<&'a str>,
    pub wants: Option<&'a [WantSpec]>,
    pub recordings: Option<&'a [String]>,
    pub monitor_new_seasons: Option<bool>,
    pub parent_id: Option<i32>,
}

pub async fn insert(db: impl PgExecutor<'_>, n: New<'_>) -> sqlx::Result<i32> {
    sqlx::query_scalar!(
        r#"INSERT INTO requests ("userId", kind, "mediaType", provider, "externalId", title, seasons, status,
        "approvedById", "decidedAt", "qualityProfileId", "languageProfileId", "libraryId", "folderId", "mediaId",
        "posterUrl", "fanartUrl", wants, recordings, "monitorNewSeasons", "parentId", "namespaceGeneration")
        VALUES ($1, $2::text::requests_kind_enum, $3, $4, $5, $6, $7,
        $8::text::requests_status_enum, $9, CASE WHEN $9::int IS NOT NULL THEN now() END,
        $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20,
        (SELECT generation FROM provider_namespaces WHERE name = $4)) RETURNING id"#,
        n.user_id,
        n.kind,
        n.title_key.media_type.as_str(),
        n.title_key.provider.as_str(),
        n.title_key.external_id,
        n.title,
        n.seasons.map(|s| Json(s.to_vec())) as Option<Json<Vec<i64>>>,
        n.status,
        n.approved_by,
        n.quality_profile_id,
        n.language_profile_id,
        n.library_id,
        n.folder_id,
        n.media_id,
        n.poster_url,
        n.fanart_url,
        n.wants.map(|w| Json(w.to_vec())) as Option<Json<Vec<WantSpec>>>,
        n.recordings,
        n.monitor_new_seasons,
        n.parent_id
    )
    .fetch_one(db)
    .await
}

/// How many of `recordings` the album already holds as a file or wants as a monitored track.
pub async fn tracks_claimed(
    db: &PgPool,
    media_id: i32,
    recordings: &[String],
) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        r#"SELECT count(DISTINCT td."recordingMbid") FROM track_details td
           JOIN items i ON i.id = td."itemId" JOIN media m ON m.id = td."mediaId"
           WHERE td."mediaId" = $1 AND td."recordingMbid"::text = ANY($2)
             AND ((i.monitored AND m.monitored)
                  OR EXISTS (SELECT 1 FROM item_parts p WHERE p."itemId" = i.id))"#,
    )
    .bind(media_id)
    .bind(recordings)
    .fetch_one(db)
    .await
}

/// The size of the target edition an album request was asked against.
pub async fn set_track_count(db: &PgPool, id: i32, count: i32) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE requests SET "trackCount" = $2 WHERE id = $1"#,
        id,
        count
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Adds to an album request scoped to some tracks the recordings it does not hold yet.
pub async fn add_recordings(
    db: impl PgExecutor<'_>,
    id: i32,
    recordings: &[String],
) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE requests SET recordings = recordings
             || ARRAY(SELECT r FROM unnest($2::text[]) WITH ORDINALITY AS n(r, i)
                      WHERE r <> ALL(recordings) ORDER BY i)
           WHERE id = $1"#,
    )
    .bind(id)
    .bind(recordings)
    .execute(db)
    .await?;
    Ok(())
}

/// Widens a pending album request to the whole album (an approval with `wholeAlbum`).
pub async fn widen(db: impl PgExecutor<'_>, id: i32) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE requests SET recordings = NULL, "trackCount" = NULL WHERE id = $1"#,
        id
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn set_art(
    db: &PgPool,
    id: i32,
    poster: Option<&str>,
    fanart: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE requests SET "posterUrl" = $2, "fanartUrl" = $3 WHERE id = $1"#,
        id,
        poster,
        fanart
    )
    .execute(db)
    .await?;
    Ok(())
}

/// `PATCH` of a pending row: `None` leaves a column, `Some(None)` clears it; false when it is no longer pending.
pub async fn patch(
    db: impl PgExecutor<'_>,
    id: i32,
    quality: Option<Option<i32>>,
    language: Option<Option<i32>>,
    library: Option<Option<i32>>,
    monitor_new_seasons: Option<Option<bool>>,
) -> sqlx::Result<bool> {
    Ok(sqlx::query!(
        r#"UPDATE requests SET
        "qualityProfileId" = CASE WHEN $2 THEN $3 ELSE "qualityProfileId" END,
        "languageProfileId" = CASE WHEN $4 THEN $5 ELSE "languageProfileId" END,
        "libraryId" = CASE WHEN $6 THEN $7 ELSE "libraryId" END,
        "folderId" = CASE WHEN $6 THEN NULL ELSE "folderId" END,
        "monitorNewSeasons" = CASE WHEN $8 THEN $9 ELSE "monitorNewSeasons" END
        WHERE id = $1 AND status = 'pending'"#,
        id,
        quality.is_some(),
        quality.flatten(),
        language.is_some(),
        language.flatten(),
        library.is_some(),
        library.flatten(),
        monitor_new_seasons.is_some(),
        monitor_new_seasons.flatten()
    )
    .execute(db)
    .await?
    .rows_affected()
        == 1)
}

/// Gives the pending volume requests of a series parent the wants and library edited on the parent.
pub async fn patch_children(
    db: &mut PgConnection,
    parent: i32,
    wants: Option<&[WantSpec]>,
    library: Option<i32>,
) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE requests SET
           wants = CASE WHEN $2 THEN $3::jsonb ELSE wants END,
           "libraryId" = CASE WHEN $4 THEN $5 ELSE "libraryId" END,
           "folderId" = CASE WHEN $4 THEN NULL ELSE "folderId" END
           WHERE "parentId" = $1 AND status = 'pending'"#,
    )
    .bind(parent)
    .bind(wants.is_some())
    .bind(wants.map(|w| Json(w.to_vec())))
    .bind(library.is_some())
    .bind(library)
    .execute(db)
    .await?;
    Ok(())
}

/// Replaces the wants of a pending request; false when it is no longer pending.
pub async fn set_wants(db: &mut PgConnection, id: i32, wants: &[WantSpec]) -> sqlx::Result<bool> {
    Ok(sqlx::query!(
        "UPDATE requests SET wants = $2 WHERE id = $1 AND status = 'pending'",
        id,
        Json(wants.to_vec()) as Json<Vec<WantSpec>>
    )
    .execute(db)
    .await?
    .rows_affected()
        == 1)
}

/// Deletes the row; `pending_only` (a requester cancelling) leaves a row that moved on. False when nothing went.
pub async fn delete(db: impl PgExecutor<'_>, id: i32, pending_only: bool) -> sqlx::Result<bool> {
    Ok(sqlx::query!(
        "DELETE FROM requests WHERE id = $1 AND (NOT $2 OR status = 'pending')",
        id,
        pending_only
    )
    .execute(db)
    .await?
    .rows_affected()
        == 1)
}

/// Follows a request; false when the caller already did.
pub async fn watch_add(db: impl PgExecutor<'_>, id: i32, user: i32) -> sqlx::Result<bool> {
    Ok(sqlx::query(
        r#"INSERT INTO request_watchers ("requestId", "userId") VALUES ($1, $2) ON CONFLICT DO NOTHING"#,
    )
    .bind(id)
    .bind(user)
    .execute(db)
    .await?
    .rows_affected()
        == 1)
}

pub async fn watch_remove(db: &PgPool, id: i32, user: i32) -> sqlx::Result<()> {
    sqlx::query(r#"DELETE FROM request_watchers WHERE "requestId" = $1 AND "userId" = $2"#)
        .bind(id)
        .bind(user)
        .execute(db)
        .await?;
    Ok(())
}

/// The watchers of the given requests as `(requestId, userId)`.
pub async fn watch_pairs(db: &mut PgConnection, ids: &[i32]) -> sqlx::Result<Vec<(i32, i32)>> {
    sqlx::query_as(
        r#"SELECT "requestId", "userId" FROM request_watchers WHERE "requestId" = ANY($1)"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await
}

/// A manager's view of a request's watchers, earliest first.
pub async fn watchers(db: &PgPool, id: i32) -> sqlx::Result<Vec<Value>> {
    sqlx::query_scalar(
        r#"SELECT jsonb_build_object('id', u.id, 'username', u.username, 'avatar', image_url(u.avatar),
        'createdAt', iso_ms(w."createdAt")) FROM request_watchers w JOIN users u ON u.id = w."userId"
        WHERE w."requestId" = $1 ORDER BY w."createdAt", w."userId""#,
    )
    .bind(id)
    .fetch_all(db)
    .await
}

/// Hands a pending row to its earliest watcher, who stops watching; false when it has no watcher.
pub async fn promote_watcher(tx: &mut PgConnection, id: i32, owner: i32) -> sqlx::Result<bool> {
    let next: Option<i32> = sqlx::query_scalar(
        r#"DELETE FROM request_watchers WHERE ("requestId", "userId") =
        (SELECT "requestId", "userId" FROM request_watchers WHERE "requestId" = $1
         ORDER BY "createdAt", "userId" LIMIT 1) RETURNING "userId""#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(next) = next else { return Ok(false) };
    sqlx::query(
        r#"UPDATE requests SET "userId" = $1 WHERE (id = $2 OR "parentId" = $2) AND "userId" = $3"#,
    )
    .bind(next)
    .bind(id)
    .bind(owner)
    .execute(tx)
    .await?;
    Ok(true)
}

/// Declines a pending row; false when it is no longer pending.
pub async fn decline(db: &PgPool, id: i32, by: i32, reason: Option<&str>) -> sqlx::Result<bool> {
    Ok(sqlx::query!(
        r#"UPDATE requests SET status = 'declined', "approvedById" = $2, "decidedAt" = now(), "declinedReason" = $3
           WHERE id = $1 AND status = 'pending'"#,
        id,
        by,
        reason
    )
    .execute(db)
    .await?
    .rows_affected()
        == 1)
}

/// Takes a pending row for approval; false when it is not pending.
pub async fn claim_approval(
    db: impl PgExecutor<'_>,
    id: i32,
    by: i32,
    media_id: Option<i32>,
) -> sqlx::Result<bool> {
    let r = sqlx::query!(
        r#"UPDATE requests SET status = 'approved', "approvedById" = $2, "decidedAt" = now(), "declinedReason" = NULL,
        "mediaId" = COALESCE($3, "mediaId") WHERE id = $1 AND status = 'pending'"#,
        id,
        by,
        media_id
    )
    .execute(db)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// What an approval changes on the row it claims (rule 23 step 6); `None` leaves a column.
#[derive(Debug, Clone, Default)]
pub struct Edits {
    pub quality_profile_id: Option<i32>,
    pub language_profile_id: Option<i32>,
    /// Resets the folder unless `folder_id` is set too.
    pub library_id: Option<i32>,
    pub folder_id: Option<i32>,
    pub monitor_new_seasons: Option<bool>,
}

/// `claim_approval` of an ADD row with the approver's edits; false when it is not pending.
pub async fn claim_edited(
    db: impl PgExecutor<'_>,
    id: i32,
    by: i32,
    e: &Edits,
) -> sqlx::Result<bool> {
    let r = sqlx::query!(
        r#"UPDATE requests SET status = 'approved', "approvedById" = $2, "decidedAt" = now(), "declinedReason" = NULL,
        "qualityProfileId" = COALESCE($3, "qualityProfileId"),
        "languageProfileId" = COALESCE($4, "languageProfileId"),
        "libraryId" = COALESCE($5, "libraryId"),
        "folderId" = CASE WHEN $6::int IS NOT NULL THEN $6 WHEN $5::int IS NOT NULL THEN NULL ELSE "folderId" END,
        "monitorNewSeasons" = COALESCE($7, "monitorNewSeasons")
        WHERE id = $1 AND status = 'pending'"#,
        id,
        by,
        e.quality_profile_id,
        e.language_profile_id,
        e.library_id,
        e.folder_id,
        e.monitor_new_seasons
    )
    .execute(db)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Rule 12b: a series' profiles, set on its pending rows.
pub async fn set_pending_profiles(
    db: impl PgExecutor<'_>,
    ids: &[i32],
    (quality, language): (Option<i32>, Option<i32>),
) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE requests SET "qualityProfileId" = COALESCE($2, "qualityProfileId"),
        "languageProfileId" = COALESCE($3, "languageProfileId") WHERE id = ANY($1) AND status = 'pending'"#,
        ids,
        quality,
        language
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Gives back the approval `by` claimed, unless the row moved on since.
pub async fn rollback_to_pending(db: &PgPool, id: i32, by: i32) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE requests SET status = 'pending', "approvedById" = NULL, "decidedAt" = NULL
           WHERE id = $1 AND status = 'approved' AND "approvedById" = $2"#,
        id,
        by
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Takes back an auto-approved row whose import failed: only while `by` still holds its approval.
pub async fn delete_claimed(db: &PgPool, id: i32, by: i32) -> sqlx::Result<()> {
    sqlx::query(
        r#"DELETE FROM requests WHERE id = $1 AND status = 'approved' AND "approvedById" = $2 AND "mediaId" IS NULL"#,
    )
    .bind(id)
    .bind(by)
    .execute(db)
    .await?;
    Ok(())
}

/// An approval whose import a restart cut short, given back to `pending`.
#[derive(sqlx::FromRow)]
pub struct Orphan {
    pub id: i32,
    pub title: String,
    #[sqlx(rename = "libraryId")]
    pub library: Option<i32>,
    /// Who had approved it.
    pub by: Option<i32>,
}

/// Gives back the approved ADD rows without a media for `hours`; a series request only while its import never
/// started (`approve` leaves its volumes without a `decidedAt` until then), with those volumes.
pub async fn reset_orphans(db: &PgPool, hours: i32) -> sqlx::Result<Vec<Orphan>> {
    sqlx::query_as(
        r#"WITH cut AS (
             SELECT p.id, p."approvedById" AS by FROM requests p
              WHERE p.kind = 'add' AND p.status = 'approved' AND p."mediaId" IS NULL AND p."parentId" IS NULL
                AND p."updatedAt" < now() - make_interval(hours => $1)
                AND (NOT EXISTS (SELECT 1 FROM requests c WHERE c."parentId" = p.id)
                  OR EXISTS (SELECT 1 FROM requests c WHERE c."parentId" = p.id AND c.status = 'approved'
                              AND c."mediaId" IS NULL AND c."decidedAt" IS NULL))
              FOR UPDATE),
           volumes AS (
             UPDATE requests c SET status = 'pending', "approvedById" = NULL FROM cut
              WHERE c."parentId" = cut.id AND c.status = 'approved' AND c."mediaId" IS NULL
                AND c."decidedAt" IS NULL)
           UPDATE requests r SET status = 'pending', "approvedById" = NULL, "decidedAt" = NULL FROM cut
            WHERE r.id = cut.id RETURNING r.id, r.title, r."libraryId", cut.by"#,
    )
    .bind(hours)
    .fetch_all(db)
    .await
}

/// Links the media of an approval that imported nothing itself (rule 23 step 8).
pub async fn link_if_unlinked(
    db: impl sqlx::PgExecutor<'_>,
    id: i32,
    media_id: i32,
) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE requests SET "mediaId" = $2 WHERE id = $1 AND status = 'approved' AND "mediaId" IS NULL"#,
        id,
        media_id
    )
    .execute(db)
    .await?;
    Ok(())
}

/// In-flight requests whose title the media holds (`onMediaImported`).
pub async fn in_flight_for_media(db: &PgPool, media_id: i32) -> sqlx::Result<Vec<Req>> {
    sqlx::query_as!(
        RawReq,
        r#"SELECT id, "userId" AS user_id, "mediaType" AS "media_type!", kind::text AS "kind!",
        provider, "externalId" AS external_id, title, status::text AS "status!", seasons AS "seasons: Json<Vec<i64>>",
        "qualityProfileId" AS quality_profile_id, "languageProfileId" AS language_profile_id,
        "libraryId" AS library_id, "folderId" AS folder_id, "mediaId" AS media_id,
        wants AS "wants: Json<Vec<WantSpec>>", recordings, "monitorNewSeasons" AS monitor_new_seasons, "parentId" AS parent_id
        FROM requests r WHERE status::text = ANY($2) AND (EXISTS (SELECT 1 FROM media_external_ids e
          WHERE e."mediaId" = $1 AND e.kind = r."mediaType" AND e.provider = r.provider
          AND e.value = r."externalId")
          OR (r."mediaType" = 'album' AND r.provider = 'musicbrainz' AND r."externalId" =
              (SELECT "releaseGroupMbid"::text FROM album_details WHERE "mediaId" = $1)))
        ORDER BY id"#,
        media_id,
        &strs(&IN_FLIGHT)
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(Req::try_from)
    .collect()
}

/// Rows linked by FK to `media_id` in one of `statuses`, optionally of one `kind`.
pub async fn linked(
    db: impl PgExecutor<'_>,
    media_id: i32,
    kind: Option<&str>,
    statuses: &[&str],
) -> sqlx::Result<Vec<Req>> {
    sqlx::query_as!(
        RawReq,
        r#"SELECT id, "userId" AS user_id, "mediaType" AS "media_type!", kind::text AS "kind!",
        provider, "externalId" AS external_id, title, status::text AS "status!", seasons AS "seasons: Json<Vec<i64>>",
        "qualityProfileId" AS quality_profile_id, "languageProfileId" AS language_profile_id,
        "libraryId" AS library_id, "folderId" AS folder_id, "mediaId" AS media_id,
        wants AS "wants: Json<Vec<WantSpec>>", recordings, "monitorNewSeasons" AS monitor_new_seasons, "parentId" AS parent_id
        FROM requests WHERE "mediaId" = $1 AND ($2::text IS NULL OR kind::text = $2)
        AND status::text = ANY($3) ORDER BY id"#,
        media_id,
        kind,
        &strs(statuses)
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(Req::try_from)
    .collect()
}

/// Media that still have an `approved` or `processing` ADD request linked (the reconcile's work list).
pub async fn media_with_open_adds(db: &PgPool) -> sqlx::Result<Vec<i32>> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT "mediaId" AS "id!" FROM requests
        WHERE kind = 'add' AND "mediaId" IS NOT NULL AND status IN ('approved', 'processing')"#
    )
    .fetch_all(db)
    .await
}

/// `onMediaImported`: link, and approve a pending row (the importer approves when known).
pub async fn adopt(db: &PgPool, id: i32, media_id: i32, approver: Option<i32>) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE requests SET "mediaId" = $2,
        "approvedById" = CASE WHEN status = 'pending' AND $3::int IS NOT NULL THEN $3 ELSE "approvedById" END,
        "decidedAt" = CASE WHEN status = 'pending' AND $3::int IS NOT NULL THEN now() ELSE "decidedAt" END,
        status = CASE WHEN status = 'pending' THEN 'approved'::requests_status_enum ELSE status END
        WHERE id = $1 AND status::text = ANY('{pending,approved,processing}')"#,
        id,
        media_id,
        approver
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Moves a row from one of `from` to `to`; false when another event already moved it.
pub async fn set_status(db: &PgPool, id: i32, to: &str, from: &[&str]) -> sqlx::Result<bool> {
    let from: Vec<String> = from.iter().map(|s| (*s).to_owned()).collect();
    Ok(sqlx::query!(
        "UPDATE requests SET status = $2::text::requests_status_enum WHERE id = $1 AND status::text = ANY($3)",
        id,
        to,
        &from
    )
    .execute(db)
    .await?
    .rows_affected()
        == 1)
}

pub async fn trim_seasons(db: &PgPool, id: i32, seasons: &[i64]) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE requests SET seasons = $2 WHERE id = $1",
        id,
        Json(seasons.to_vec()) as Json<Vec<i64>>
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Declines the rows and unlinks the media (`onSeasonMonitorChange`).
pub async fn decline_unlink(db: &PgPool, id: i32, reason: &str) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE requests SET status = 'declined', "declinedReason" = $2, "mediaId" = NULL
           WHERE id = $1 AND status IN ('pending', 'approved', 'processing')"#,
        id,
        reason
    )
    .execute(db)
    .await?;
    Ok(())
}

/// An `available` row whose season left the monitored set: terminal, no longer blocks a re-request.
pub async fn remove_unlink(db: &PgPool, id: i32) -> sqlx::Result<()> {
    sqlx::query!(
        r#"UPDATE requests SET status = 'removed', "mediaId" = NULL WHERE id = $1 AND status = 'available'"#,
        id
    )
    .execute(db)
    .await?;
    Ok(())
}

/// The ADD rows linked to a media that left the library or was unmonitored: in-flight are declined with
/// `reason`, `available` become `removed`, all unlinked; the ids moved.
pub async fn retire_linked(
    db: &mut PgConnection,
    media_id: i32,
    reason: &str,
) -> sqlx::Result<Vec<i32>> {
    let mut ids: Vec<i32> = sqlx::query_scalar(
        r#"UPDATE requests SET status = 'declined', "declinedReason" = $2, "mediaId" = NULL
        WHERE "mediaId" = $1 AND kind = 'add' AND status IN ('pending', 'approved', 'processing')
        RETURNING id"#,
    )
    .bind(media_id)
    .bind(reason)
    .fetch_all(&mut *db)
    .await?;
    ids.extend(
        sqlx::query_scalar::<_, i32>(
            r#"UPDATE requests SET status = 'removed', "mediaId" = NULL
        WHERE "mediaId" = $1 AND kind = 'add' AND status = 'available' RETURNING id"#,
        )
        .bind(media_id)
        .fetch_all(db)
        .await?,
    );
    Ok(ids)
}

/// `onMediaRemoved` in the delete's transaction: delete rows are done, add rows are declined.
pub async fn resolve_removed(db: &mut PgConnection, media_id: i32) -> sqlx::Result<Vec<i32>> {
    let mut ids: Vec<i32> = sqlx::query_scalar(
        r#"UPDATE requests SET status = 'approved', "declinedReason" = NULL, "mediaId" = NULL
        WHERE "mediaId" = $1 AND kind = 'delete' AND status IN ('pending', 'approved', 'processing')
        RETURNING id"#,
    )
    .bind(media_id)
    .fetch_all(&mut *db)
    .await?;
    ids.extend(retire_linked(db, media_id, "Media removed from library").await?);
    Ok(ids)
}

/// The monitored season numbers of a series plus `season` (just unmonitored): what a whole-series request covered.
pub async fn monitored_seasons(db: &PgPool, media_id: i32, season: i64) -> sqlx::Result<Vec<i64>> {
    let season = i32::try_from(season).unwrap_or_default();
    let nums = sqlx::query_scalar!(
        r#"SELECT "number" AS "n!" FROM item_groups
        WHERE "mediaId" = $1 AND (monitored OR "number" = $2) ORDER BY 1"#,
        media_id,
        season
    )
    .fetch_all(db)
    .await?;
    Ok(nums.into_iter().map(i64::from).collect())
}

/// The regular season numbers of a library series.
pub async fn regular_seasons(db: &PgPool, media_id: i32) -> sqlx::Result<Vec<i64>> {
    sqlx::query_scalar(
        r#"SELECT "number"::bigint FROM item_groups WHERE "mediaId" = $1 AND "number" > 0 ORDER BY 1"#,
    )
    .bind(media_id)
    .fetch_all(db)
    .await
}

/// Whole media monitored; a series gets its seasons and its new-seasons policy instead (`applyMonitoredForRequestScope`).
pub async fn monitor_scope(
    st: &crate::state::AppState,
    media_id: i32,
    seasons: Option<&[i64]>,
    follow_new: Option<bool>,
) -> sqlx::Result<()> {
    let mut tx = st.db.begin().await?;
    let kind = sqlx::query_scalar!(
        "SELECT type FROM media WHERE id = $1 FOR NO KEY UPDATE",
        media_id
    )
    .fetch_optional(&mut *tx)
    .await?;
    if kind.as_deref() == Some("album") {
        let change =
            crate::media::service::apply_media_monitored(&mut tx, &[media_id], true).await?;
        tx.commit().await?;
        change.announce(st).await;
        return Ok(());
    }
    if kind.as_deref() != Some("series") {
        sqlx::query!(
            "UPDATE media SET monitored = true WHERE id = $1 AND NOT monitored",
            media_id
        )
        .execute(&mut *tx)
        .await?;
        return tx.commit().await;
    }
    let scope = seasons.filter(|s| !s.is_empty());
    let nums: Vec<i32> = scope
        .unwrap_or_default()
        .iter()
        .filter_map(|n| i32::try_from(*n).ok())
        .collect();
    let latest = sqlx::query_scalar!(
        r#"SELECT MAX("number") FROM item_groups WHERE "mediaId" = $1"#,
        media_id
    )
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query!(
        r#"WITH flipped AS (
             UPDATE item_groups SET monitored = true
             WHERE "mediaId" = $1 AND NOT monitored AND ($2::boolean AND "number" > 0 OR "number" = ANY($3))
             RETURNING id)
           UPDATE items SET monitored = true WHERE "groupId" IN (SELECT id FROM flipped)"#,
        media_id,
        scope.is_none(),
        &nums
    )
    .execute(&mut *tx)
    .await?;
    let derived = scope.is_none() || latest.is_none_or(|l| nums.contains(&l));
    if follow_new.unwrap_or(derived) {
        sqlx::query!(
            r#"UPDATE media SET "monitorNewSeasons" = true WHERE id = $1 AND NOT "monitorNewSeasons""#,
            media_id
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

/// Episodes of a media, for the coverage check of `onImportComplete`.
pub struct Ep {
    pub season_number: i32,
    pub season_monitored: bool,
    pub number: i32,
    pub monitored: bool,
    pub has_file: bool,
}

pub async fn episodes(db: &PgPool, media_id: i32) -> sqlx::Result<Vec<Ep>> {
    sqlx::query_as!(
        Ep,
        r#"SELECT s."number" AS season_number, s.monitored AS season_monitored,
        e."number" AS "number!", e.monitored,
        EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = e.id) AS "has_file!"
        FROM item_groups s JOIN items e ON e."groupId" = s.id WHERE s."mediaId" = $1
        ORDER BY s."number", e."number", e.id"#,
        media_id
    )
    .fetch_all(db)
    .await
}

pub async fn file_count(db: &PgPool, media_id: i32) -> sqlx::Result<i64> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM media_files WHERE "mediaId" = $1"#,
        media_id
    )
    .fetch_one(db)
    .await
}

/// Where the list and the resolved row share one query: `id`, scope and filters are all optional.
pub struct Filter<'a> {
    pub id: Option<i32>,
    pub user_id: Option<i32>,
    pub libraries: Option<&'a [i32]>,
    pub status: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub title: Option<(&'a str, &'a str)>,
    pub media_type: Option<MediaKind>,
    /// The request kinds a client renders; `None` is every kind.
    pub kinds: Option<&'a [String]>,
    /// An age-limited viewer: a request whose library title is out of their visibility is left out.
    pub visibility: Option<&'a Visibility>,
    /// Only a media of these libraries is embedded (a key's, `api-keys.md` rule 7); `None` is any.
    pub media_libraries: Option<&'a [i32]>,
}

pub async fn count(db: &PgPool, f: &Filter<'_>) -> sqlx::Result<i64> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM requests r
        LEFT JOIN media m ON m.id = (SELECT e."mediaId" FROM media_external_ids e
          WHERE e.kind = r."mediaType" AND e.provider = r.provider AND e.value = r."externalId"
          ORDER BY e."mediaId" LIMIT 1)
        WHERE ($1::int IS NULL OR r.id = $1) AND ($2::int IS NULL OR r."userId" = $2)
        AND ($3::int[] IS NULL OR r."libraryId" IS NULL OR r."libraryId" = ANY($3))
        AND ($4::text IS NULL OR r.status::text = $4) AND ($5::text IS NULL OR r.kind::text = $5)
        AND ($6::text IS NULL OR (r.provider = $6 AND r."externalId" = $8))
        AND ($7::text IS NULL OR r."mediaType" = $7)
        AND ($9::text[] IS NULL OR r."mediaType" = ANY($9))
        AND ($1::int IS NOT NULL OR r."parentId" IS NULL)
        AND ($10::int[] IS NULL OR m.id IS NULL OR media_visible(m."libraryId", m.type, m."ageRating", $10, $11, $12))"#,
        f.id,
        f.user_id,
        f.libraries,
        f.status,
        f.kind,
        f.title.map(|t| t.0),
        f.media_type.map(MediaKind::as_str),
        f.title.map(|t| t.1),
        f.kinds,
        f.visibility.map(|v| v.libs.as_slice()),
        f.visibility.and_then(|v| v.max_age),
        f.visibility.is_some_and(|v| v.unrated)
    )
    .fetch_one(db)
    .await
}

/// Request rows as JSON with the embedded public identities and the library media joined by
/// the title they name (rules 5, 6, 8), newest first.
pub async fn rows(
    db: &PgPool,
    f: &Filter<'_>,
    limit: i64,
    offset: i64,
) -> sqlx::Result<Vec<Value>> {
    sqlx::query_scalar!(
        r#"SELECT jsonb_build_object(
  'id', r.id, 'createdAt', iso_ms(r."createdAt"), 'updatedAt', iso_ms(r."updatedAt"),
  'user', CASE WHEN u.id IS NULL THEN 'null'::jsonb
    ELSE jsonb_build_object('id', u.id, 'username', u.username, 'avatar', image_url(u.avatar)) END,
  'userId', r."userId", 'mediaType', r."mediaType", 'kind', r.kind::text,
  'tmdbId', CASE WHEN r.provider = $10 THEN r."externalId"::int END,
  'title', r.title, 'status', r.status::text,
  'approvedBy', CASE WHEN ab.id IS NULL THEN 'null'::jsonb
    ELSE jsonb_build_object('id', ab.id, 'username', ab.username, 'avatar', image_url(ab.avatar)) END,
  'approvedById', r."approvedById", 'declinedReason', r."declinedReason",
  'qualityProfileId', r."qualityProfileId", 'languageProfileId', r."languageProfileId",
  'libraryId', r."libraryId",
  'media', CASE WHEN m.id IS NULL THEN 'null'::jsonb ELSE
    jsonb_build_object('id', m.id, 'createdAt', iso_ms(m."createdAt"), 'updatedAt', iso_ms(m."updatedAt"),
      'title', m.title, 'originalTitle', m."originalTitle", 'alternativeTitles', m."alternativeTitles",
      'year', m.year, 'type', m.type, 'tmdbId', ids.tmdb, 'imdbId', ids.imdb, 'tvdbId', ids.tvdb,
      'overview', m.overview, 'status', m.status::text, 'monitored', m.monitored,
      'monitoring', CASE WHEN m.type = 'series' THEN series_monitoring(m.id, m."monitorNewSeasons")
                         WHEN m.type = 'album' THEN album_monitoring(m.id) END,
      'libraryId', m."libraryId", 'preferredProvider', m."preferredProvider", 'folderName', m."folderName",
      'posterUrl', image_url(m."posterUrl"), 'metadataRefreshedAt', iso_ms(m."metadataRefreshedAt"),
      'fanartUrl', image_url(m."fanartUrl"), 'logoUrl', image_url(m."logoUrl"),
      'additionalFanartUrls', to_jsonb(image_urls(m."additionalFanartUrls")))
    || jsonb_build_object('rating', m.rating, 'genres', m.genres, 'tmdbCollectionId', coll.tmdb_id,
      'tmdbCollectionName', coll.name, 'runtime', m.runtime, 'releaseDate', dates.release_date,
      'inCinemas', dates.cinema_date, 'digitalRelease', dates.digital_date, 'physicalRelease', dates.physical_date,
      'minimumAvailability', w."minimumAvailability", 'qualityProfileId', w."qualityProfileId",
      'languageProfileId', m."languageProfileId", 'addedById', m."addedById", 'path', NULL) END,
  'mediaId', r."mediaId", 'seasons', r.seasons, 'posterUrl', image_url(r."posterUrl"), 'fanartUrl', image_url(r."fanartUrl")
) || jsonb_build_object('provider', r.provider, 'externalId', r."externalId")
|| CASE WHEN r."mediaType" = 'book' THEN jsonb_build_object('wants', r.wants, 'parentId', r."parentId") ELSE '{}'::jsonb END
|| CASE WHEN r."mediaType" = 'book' AND EXISTS (SELECT 1 FROM requests k WHERE k."parentId" = r.id) THEN
  jsonb_build_object('monitorNewSeasons', r."monitorNewSeasons",
    'collectionId', (SELECT x."collectionId" FROM collection_external_ids x
                      WHERE x.provider = r.provider AND x.value = r."externalId"),
    'volumes', (SELECT jsonb_agg(jsonb_build_object('requestId', k.id, 'externalId', k."externalId",
                  'title', k.title, 'status', k.status::text, 'mediaId', k."mediaId",
                  'declinedReason', k."declinedReason") ORDER BY k.id)
                FROM requests k WHERE k."parentId" = r.id),
    'progress', (SELECT jsonb_build_object('total', count(*),
                  'available', count(*) FILTER (WHERE k.status = 'available'),
                  'processing', count(*) FILTER (WHERE k.status = 'processing'),
                  'declined', count(*) FILTER (WHERE k.status = 'declined'))
                FROM requests k WHERE k."parentId" = r.id),
    'follow', (SELECT jsonb_build_object('inactive', r.status::text <> ALL('{approved,processing,available}'))
                FROM series_watches w WHERE w."requestId" = r.id))
  ELSE '{}'::jsonb END
|| CASE WHEN r."mediaType" = 'series' THEN
  jsonb_build_object('monitorNewSeasons', r."monitorNewSeasons",
    'followsNewSeasons', COALESCE(m."monitorNewSeasons", false)) ELSE '{}'::jsonb END
|| CASE WHEN r."mediaType" = 'album' THEN
  jsonb_build_object('recordings', r.recordings, 'trackCount', r."trackCount") ELSE '{}'::jsonb END AS "json!: Value"
FROM requests r
LEFT JOIN users u ON u.id = r."userId"
LEFT JOIN users ab ON ab.id = r."approvedById"
LEFT JOIN media m ON m.id = COALESCE(
  (SELECT v.id FROM media v WHERE v.id = r."mediaId" AND ($18::int[] IS NULL OR v."libraryId" = ANY($18))),
  (SELECT e."mediaId" FROM media_external_ids e
  WHERE e.kind = r."mediaType" AND e.provider = r.provider AND e.value = r."externalId"
    AND ($18::int[] IS NULL OR EXISTS (SELECT 1 FROM media v
      WHERE v.id = e."mediaId" AND v."libraryId" = ANY($18)))
  ORDER BY e."mediaId" LIMIT 1))
LEFT JOIN wants w ON w."mediaId" = m.id AND w.family = 'video'
LEFT JOIN LATERAL (SELECT max(value) FILTER (WHERE provider = $10)::int AS tmdb,
  max(value) FILTER (WHERE provider = $11)::int AS tvdb,
  max(value) FILTER (WHERE provider = $12) AS imdb
  FROM media_external_ids WHERE "mediaId" = m.id) ids ON true
LEFT JOIN LATERAL (SELECT c.id AS cid, x.value::int AS tmdb_id, NULLIF(c.name, '') AS name
  FROM collection_entries e JOIN collections c ON c.id = e."collectionId"
  JOIN collection_external_ids x ON x."collectionId" = c.id AND x.provider = 'tmdb'
  WHERE e."mediaId" = m.id AND e."itemId" IS NULL ORDER BY c.id LIMIT 1) coll ON true
LEFT JOIN LATERAL (SELECT max(date) FILTER (WHERE kind = 'cinema') AS cinema_date,
             max(date) FILTER (WHERE kind = 'digital') AS digital_date,
             max(date) FILTER (WHERE kind = 'physical') AS physical_date,
             max(date) FILTER (WHERE kind = 'release') AS release_date
           FROM media_release_dates WHERE "mediaId" = m.id AND "editionId" IS NULL) dates ON true
WHERE ($1::int IS NULL OR r.id = $1) AND ($2::int IS NULL OR r."userId" = $2)
AND ($3::int[] IS NULL OR r."libraryId" IS NULL OR r."libraryId" = ANY($3))
AND ($4::text IS NULL OR r.status::text = $4) AND ($5::text IS NULL OR r.kind::text = $5)
AND ($6::text IS NULL OR (r.provider = $6 AND r."externalId" = $13))
AND ($7::text IS NULL OR r."mediaType" = $7)
AND ($14::text[] IS NULL OR r."mediaType" = ANY($14))
AND ($1::int IS NOT NULL OR r."parentId" IS NULL)
AND ($15::int[] IS NULL OR m.id IS NULL OR media_visible(m."libraryId", m.type, m."ageRating", $15, $16, $17))
ORDER BY (r.status = 'pending') DESC, r."createdAt" DESC, r.id ASC LIMIT $8 OFFSET $9"#,
        f.id,
        f.user_id,
        f.libraries,
        f.status,
        f.kind,
        f.title.map(|t| t.0),
        f.media_type.map(MediaKind::as_str),
        limit,
        offset,
        external_ids::TMDB,
        external_ids::TVDB,
        external_ids::IMDB,
        f.title.map(|t| t.1),
        f.kinds,
        f.visibility.map(|v| v.libs.as_slice()),
        f.visibility.and_then(|v| v.max_age),
        f.visibility.is_some_and(|v| v.unrated),
        f.media_libraries
    )
    .fetch_all(db)
    .await
}

/// Comments of a request with their authors, oldest first.
pub async fn comments(db: &PgPool, request_id: i32) -> sqlx::Result<Vec<Value>> {
    sqlx::query_scalar!(
        r#"SELECT jsonb_build_object('id', c.id, 'createdAt', iso_ms(c."createdAt"), 'updatedAt', iso_ms(c."updatedAt"),
  'requestId', c."requestId",
  'user', CASE WHEN u.id IS NULL THEN 'null'::jsonb
    ELSE jsonb_build_object('id', u.id, 'username', u.username, 'avatar', image_url(u.avatar)) END,
  'userId', c."userId", 'message', c.message) AS "json!: Value"
FROM request_comments c LEFT JOIN users u ON u.id = c."userId"
WHERE c."requestId" = $1 ORDER BY c."createdAt" ASC, c.id ASC"#,
        request_id
    )
    .fetch_all(db)
    .await
}

pub struct Comment {
    pub id: i32,
    pub user_id: i32,
    pub request_id: i32,
}

pub async fn comment_find(db: &PgPool, id: i32) -> sqlx::Result<Option<Comment>> {
    sqlx::query_as!(
        Comment,
        r#"SELECT id, "userId" AS user_id, "requestId" AS request_id FROM request_comments WHERE id = $1"#,
        id
    )
    .fetch_optional(db)
    .await
}

/// The saved comment of `POST :id/comments` (rule 27), its request embedded without relation ids.
pub async fn comment_insert(
    db: &PgPool,
    request_id: i32,
    user_id: i32,
    message: &str,
) -> sqlx::Result<Value> {
    sqlx::query_scalar!(
        r#"WITH c AS (INSERT INTO request_comments ("requestId", "userId", message) VALUES ($1, $2, $3)
          RETURNING id, "createdAt", "updatedAt", message)
        SELECT jsonb_build_object('id', c.id, 'createdAt', iso_ms(c."createdAt"), 'updatedAt', iso_ms(c."updatedAt"),
          'requestId', $1::int, 'userId', $2::int, 'message', c.message) AS "json!: Value" FROM c"#,
        request_id,
        user_id,
        message
    )
    .fetch_one(db)
    .await
}

pub async fn comment_delete(db: &PgPool, id: i32) -> sqlx::Result<()> {
    sqlx::query!("DELETE FROM request_comments WHERE id = $1", id)
        .execute(db)
        .await?;
    Ok(())
}

/// A user's public identity, as embedded everywhere (rule 6).
pub async fn identity(db: &PgPool, id: i32) -> sqlx::Result<Value> {
    Ok(sqlx::query_scalar!(
        r#"SELECT jsonb_build_object('id', id, 'username', username, 'avatar', image_url(avatar)) AS "json!: Value"
        FROM users WHERE id = $1"#,
        id
    )
    .fetch_optional(db)
    .await?
    .unwrap_or(Value::Null))
}

#[derive(Debug, Clone)]
pub struct RuleRow {
    pub id: i32,
    pub name: String,
    pub criteria: Json<Value>,
}

pub async fn rules_enabled(db: &PgPool) -> sqlx::Result<Vec<RuleRow>> {
    sqlx::query_as!(
        RuleRow,
        r#"SELECT id, name, criteria AS "criteria: Json<Value>" FROM auto_approval_rules
        WHERE enabled = true ORDER BY id"#
    )
    .fetch_all(db)
    .await
}

pub async fn rule_list(db: &PgPool) -> sqlx::Result<Vec<Value>> {
    sqlx::query_scalar!(
        r#"SELECT jsonb_build_object('id', id, 'createdAt', iso_ms("createdAt"), 'updatedAt', iso_ms("updatedAt"),
        'name', name, 'enabled', enabled, 'criteria', criteria) AS "json!: Value"
        FROM auto_approval_rules ORDER BY name ASC, id ASC"#
    )
    .fetch_all(db)
    .await
}

pub async fn rule_find(db: &PgPool, id: i32) -> sqlx::Result<Option<Value>> {
    sqlx::query_scalar!(
        r#"SELECT jsonb_build_object('id', id, 'createdAt', iso_ms("createdAt"), 'updatedAt', iso_ms("updatedAt"),
        'name', name, 'enabled', enabled, 'criteria', criteria) AS "json!: Value"
        FROM auto_approval_rules WHERE id = $1"#,
        id
    )
    .fetch_optional(db)
    .await
}

pub async fn rule_insert(
    db: &PgPool,
    name: &str,
    enabled: bool,
    criteria: &Value,
) -> sqlx::Result<Value> {
    sqlx::query_scalar!(
        r#"WITH r AS (INSERT INTO auto_approval_rules (name, enabled, criteria) VALUES ($1, $2, $3) RETURNING *)
        SELECT jsonb_build_object('id', id, 'createdAt', iso_ms("createdAt"), 'updatedAt', iso_ms("updatedAt"),
        'name', name, 'enabled', enabled, 'criteria', criteria) AS "json!: Value" FROM r"#,
        name,
        enabled,
        criteria
    )
    .fetch_one(db)
    .await
}

pub async fn rule_update(
    db: &PgPool,
    id: i32,
    name: &str,
    enabled: bool,
    criteria: &Value,
) -> sqlx::Result<Option<Value>> {
    sqlx::query_scalar!(
        r#"WITH r AS (UPDATE auto_approval_rules SET name = $2, enabled = $3, criteria = $4 WHERE id = $1 RETURNING *)
        SELECT jsonb_build_object('id', id, 'createdAt', iso_ms("createdAt"), 'updatedAt', iso_ms("updatedAt"),
        'name', name, 'enabled', enabled, 'criteria', criteria) AS "json!: Value" FROM r"#,
        id,
        name,
        enabled,
        criteria
    )
    .fetch_optional(db)
    .await
}

pub async fn rule_delete(db: &PgPool, id: i32) -> sqlx::Result<bool> {
    Ok(
        sqlx::query!("DELETE FROM auto_approval_rules WHERE id = $1", id)
            .execute(db)
            .await?
            .rows_affected()
            == 1,
    )
}

/// Locks media `id` and reports whether it still holds the request's title key.
pub async fn lock_media_holding(
    db: &mut PgConnection,
    id: i32,
    t: &TitleKey,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM (SELECT id FROM media WHERE id = $1 FOR NO KEY UPDATE) m
             JOIN media_external_ids e ON e."mediaId" = m.id
             WHERE e.kind = $2 AND e.provider = $3 AND e.value = $4)"#,
    )
    .bind(id)
    .bind(t.media_type.as_str())
    .bind(t.provider.as_str())
    .bind(&t.external_id)
    .fetch_one(db)
    .await
}
