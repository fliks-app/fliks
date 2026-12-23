//! `watchlist.*` host calls (`plugins.md` rule 87): a plugin's list as a playlist, and requests made as the user.
use super::imports::{db_err, host_err};
use super::runtime::HostError;
use super::runtime::fliks::plugin::watchlist as w;
use super::watched::linked;
use crate::http::auth::Authed;
use crate::libraries::{Visibility, visibility};
use crate::state::AppState;
use axum::http::StatusCode;
use fliks_domain::{
    acl::{Action, Subject},
    external_id::Namespace,
    media::kind::MediaKind,
};
use serde_json::json;
use sqlx::PgPool;

const MAX_TITLES: usize = 2_000;

fn kind_of(t: &w::WatchTitle) -> Result<MediaKind, HostError> {
    MediaKind::parse(&t.kind)
        .filter(|k| k.is_video())
        .ok_or_else(|| host_err("ERR_VALIDATION", "a watchlist title is a movie or a series"))
}

/// The media of the libraries of `vis` holding the first of the title's ids that one does.
async fn held(
    db: &PgPool,
    kind: MediaKind,
    t: &w::WatchTitle,
    vis: &Visibility,
) -> Result<Vec<i32>, HostError> {
    for e in &t.ids {
        let Some(p @ (Namespace::TMDB | Namespace::TVDB | Namespace::IMDB)) =
            Namespace::parse(&e.provider)
        else {
            continue;
        };
        let Some(value) = p.core().and_then(|c| c.normalize(&e.value)) else {
            continue;
        };
        let media = crate::media::external_ids::all_in_libraries(db, kind, p, &value, vis)
            .await
            .map_err(db_err)?;
        if !media.is_empty() {
            return Ok(media);
        }
    }
    Ok(Vec::new())
}

/// The item to watch of `media`: the movie's, or the first episode with a file the user has not completed.
async fn next_item(
    db: &PgPool,
    user: i32,
    kind: MediaKind,
    media: i32,
) -> Result<Option<i32>, HostError> {
    if kind == MediaKind::Movie {
        return crate::playback::item_of(db, media, None)
            .await
            .map_err(db_err);
    }
    sqlx::query_scalar(
        r#"SELECT i.id FROM items i JOIN item_groups g ON g.id = i."groupId"
           WHERE g."mediaId" = $1 AND g."number" > 0 AND i."number" IS NOT NULL
             AND EXISTS (SELECT 1 FROM item_parts p WHERE p."itemId" = i.id)
             AND NOT EXISTS (SELECT 1 FROM playback_states s
                             WHERE s."userId" = $2 AND s."itemId" = i.id AND s.completed)
           ORDER BY g."number", i."number", i.id LIMIT 1"#,
    )
    .bind(media)
    .bind(user)
    .fetch_optional(db)
    .await
    .map_err(db_err)
}

pub async fn set(
    st: &AppState,
    plugin: &str,
    user: u32,
    name: &str,
    titles: &[w::WatchTitle],
) -> Result<Vec<bool>, HostError> {
    let id = linked(&st.db, plugin, user).await?;
    if titles.len() > MAX_TITLES {
        return Err(host_err(
            "ERR_VALIDATION",
            format!("at most {MAX_TITLES} titles"),
        ));
    }
    let vis = crate::requests::services::visibility_of_user(st, id)
        .await
        .map_err(db_err)?;
    let (mut items, mut out) = (vec![], Vec::with_capacity(titles.len()));
    for t in titles {
        let kind = kind_of(t)?;
        let media = held(&st.db, kind, t, &vis).await?;
        out.push(!media.is_empty());
        // Copies of one title would repeat it: the first with something to watch stands for all.
        for m in media {
            if let Some(i) = next_item(&st.db, id, kind, m).await? {
                items.extend(u32::try_from(i));
                break;
            }
        }
    }
    crate::acquisition::playlist_sync(st, plugin, user, name, &items).await?;
    Ok(out)
}

pub async fn request(
    st: &AppState,
    plugin: &str,
    user: u32,
    title: w::WatchTitle,
) -> Result<w::RequestOutcome, HostError> {
    let id = linked(&st.db, plugin, user).await?;
    let kind = kind_of(&title)?;
    let tmdb = title
        .ids
        .iter()
        .find(|e| e.provider == "tmdb")
        .and_then(|e| e.value.parse::<i32>().ok())
        .ok_or_else(|| host_err("ERR_VALIDATION", "a requested title needs its tmdb id"))?;
    let Some(who) = Authed::load(&st.db, id).await.map_err(db_err)? else {
        return Ok(w::RequestOutcome::Refused);
    };
    let vis = visibility(&st.db, &who).await.map_err(db_err)?;
    if !held(&st.db, kind, &title, &vis).await?.is_empty() {
        return Ok(w::RequestOutcome::Already);
    }
    let refused = |why: String| {
        tracing::info!(plugin, user, tmdb, "watchlist request refused: {why}");
        Ok(w::RequestOutcome::Refused)
    };
    if let Err(e) = who.require(Action::Create, Subject::FliksRequest) {
        return refused(e.text());
    }
    let body = json!({"mediaType": kind.as_str(), "tmdbId": tmdb, "title": title.title});
    let dto = match crate::requests::dto::create_request(&st.namespaces(), body, false) {
        Ok(dto) => dto,
        Err(e) => return Err(host_err("ERR_VALIDATION", e.text())),
    };
    let st = st.clone();
    // Its own task: the call's deadline only stops waiting, never a create half done.
    let made =
        tokio::spawn(async move { crate::requests::flow::create(&st, &who, dto).await }).await;
    match made.map_err(|e| host_err("ERR_INTERNAL", e.to_string()))? {
        Ok(_) => Ok(w::RequestOutcome::Requested),
        Err(e) => match e.status() {
            StatusCode::CONFLICT => Ok(w::RequestOutcome::Already),
            StatusCode::FORBIDDEN => Ok(w::RequestOutcome::Quota),
            StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND => refused(e.text()),
            _ => Err(host_err("ERR_INTERNAL", e.text())),
        },
    }
}
