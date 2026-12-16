//! Music discovery (`docs/spec/provider-plugins.md` rule 18g): top tracks, similar artists, track popularity
//! and trends, each from the first provider of `music.discovery_order` that declares it.
use crate::{
    metadata::{ArtistRef, Discovery, MetadataProvider, TrackRef, Upstream},
    state::AppState,
};
use fliks_domain::{
    external_id::Namespace,
    metadata::{language::Resolved, limiter::Priority},
    music::discovery::{SimilarArtist, TopTrack},
};
use futures_util::{FutureExt, future::BoxFuture};
use serde_json::Value;
use sqlx::PgPool;
use std::sync::Arc;

/// Tracks of the artist's page and entries of its neighbours.
pub const TOP_LIMIT: usize = 10;
pub const SIMILAR_LIMIT: usize = 20;
/// Tracks asked in one popularity call.
const POPULARITY_BATCH: usize = 100;

/// What a walk found: the answer of the first provider that gave one, and the first failure before it.
pub struct Walked<T> {
    pub provider: Option<Namespace>,
    pub items: T,
    pub failed: Option<Upstream>,
}

impl<T> Walked<T> {
    pub fn degraded(&self) -> bool {
        self.failed.is_some()
    }
}

/// The available providers declaring `d`, in `music.discovery_order`, less `music.discovery_disabled`.
pub async fn providers(st: &AppState, d: Discovery) -> Vec<Arc<dyn MetadataProvider>> {
    st.metadata
        .capable(
            &st.db,
            "music.discovery_order",
            "music.discovery_disabled",
            |p| p.has_discovery(d),
        )
        .await
}

/// The answer of the first provider that answers; a failure moves to the next, an empty answer is an answer.
async fn walk<T: Default>(
    providers: Vec<Arc<dyn MetadataProvider>>,
    ask: impl Fn(Arc<dyn MetadataProvider>) -> BoxFuture<'static, Result<T, Upstream>>,
) -> Walked<T> {
    let mut failed = None;
    for p in providers {
        let id = p.id();
        match ask(p).await {
            Ok(items) => {
                return Walked {
                    provider: Some(id),
                    items,
                    failed,
                };
            }
            Err(e) => {
                tracing::warn!("{id} discovery skipped: {e}");
                failed.get_or_insert(e);
            }
        }
    }
    Walked {
        provider: None,
        items: T::default(),
        failed,
    }
}

/// The artist's most listened tracks, through the snapshot of the provider that answers.
pub async fn top_tracks(
    st: &AppState,
    artist: &ArtistRef,
    prio: Priority,
) -> Walked<Vec<TopTrack>> {
    let md = st.metadata.clone();
    let artist = Arc::new(artist.clone());
    walk(providers(st, Discovery::TopTracks).await, |p| {
        let (md, artist) = (md.clone(), artist.clone());
        async move {
            let id = p.id();
            let fetch = {
                let artist = artist.clone();
                move || async move { p.top_tracks(&artist, TOP_LIMIT, prio).await }.boxed()
            };
            match &artist.mbid {
                Some(mbid) => md
                    .discovery(id, "top-tracks", mbid, prio, fetch)
                    .await
                    .map_err(into_upstream),
                None => fetch().await,
            }
        }
        .boxed()
    })
    .await
}

/// The artists closest to this one, through the snapshot of the provider that answers.
pub async fn similar_artists(
    st: &AppState,
    artist: &ArtistRef,
    prio: Priority,
) -> Walked<Vec<SimilarArtist>> {
    let md = st.metadata.clone();
    let artist = Arc::new(artist.clone());
    walk(providers(st, Discovery::SimilarArtists).await, |p| {
        let (md, artist) = (md.clone(), artist.clone());
        async move {
            let id = p.id();
            let fetch = {
                let artist = artist.clone();
                move || async move { p.similar_artists(&artist, SIMILAR_LIMIT, prio).await }.boxed()
            };
            match &artist.mbid {
                Some(mbid) => md
                    .discovery(id, "similar", mbid, prio, fetch)
                    .await
                    .map_err(into_upstream),
                None => fetch().await,
            }
        }
        .boxed()
    })
    .await
}

/// The week's most listened albums, artists or recordings as search records, with the provider that answered;
/// kept an hour per provider order, and the last copy answers when every provider fails.
pub async fn trending(
    st: &AppState,
    target: &str,
    lang: &Resolved,
    prio: Priority,
) -> Result<Option<(Namespace, Vec<Value>)>, (Namespace, Upstream)> {
    let ps = providers(st, Discovery::Trending).await;
    let Some(first_ns) = ps.first().map(|p| p.id()) else {
        return Ok(None);
    };
    let order: Vec<String> = ps.iter().map(|p| p.id().to_string()).collect();
    let key = format!(
        "trending:{target}:{}:{}:{}",
        lang.tmdb_locale,
        lang.region,
        order.join(",")
    );
    let call = async {
        let lang = Arc::new(lang.clone());
        let target = target.to_owned();
        let w = walk(ps, |p| {
            let (lang, target) = (lang.clone(), target.clone());
            async move { p.trending(&target, &lang, prio).await }.boxed()
        })
        .await;
        match w.provider {
            Some(p) => Ok(serde_json::json!({"provider": p.as_str(), "records": w.items})),
            None => Err(w.failed.unwrap_or_else(|| Upstream::new(None, "no trends"))),
        }
    };
    let body = st
        .metadata
        .fresh_or_stale(key, call)
        .await
        .map_err(|e| (first_ns, e))?;
    let provider = body["provider"].as_str().and_then(Namespace::parse);
    let records = body["records"].as_array().cloned().unwrap_or_default();
    Ok(provider.map(|p| (p, records)))
}

fn into_upstream(e: crate::metadata::MetaError) -> Upstream {
    match e {
        crate::metadata::MetaError::Upstream(u) => u,
        crate::metadata::MetaError::Db(e) => Upstream::new(None, e.to_string()),
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    item: i32,
    title: Option<String>,
    album: String,
    artist: Option<String>,
    duration: Option<i32>,
    recording: Option<String>,
    isrc: Option<String>,
}

/// Stores the popularity of the tracks of the album `media` asked of the first provider that knows it.
/// A failure is logged and changes nothing; no provider is no call.
pub async fn fill_popularity(st: &AppState, media: i32) {
    let ps = providers(st, Discovery::TrackPopularity).await;
    if ps.is_empty() {
        return;
    }
    if let Err(e) = fill(st, ps, media).await {
        tracing::warn!("album {media}: popularity not filled: {e}");
    }
}

async fn fill(st: &AppState, ps: Vec<Arc<dyn MetadataProvider>>, media: i32) -> Result<(), String> {
    let rows = rows(&st.db, media).await.map_err(|e| e.to_string())?;
    let refs: Vec<TrackRef> = rows
        .iter()
        .map(|r| TrackRef {
            title: r.title.clone().unwrap_or_default(),
            artist: r.artist.clone().unwrap_or_default(),
            album: Some(r.album.clone()),
            duration_ms: r.duration.and_then(|d| u32::try_from(d).ok()),
            recording_id: r.recording.clone(),
            isrc: r.isrc.clone(),
        })
        .collect();
    let refs = Arc::new(refs);
    let w = walk(ps, |p| {
        let refs = refs.clone();
        async move {
            let mut values = Vec::with_capacity(refs.len());
            for chunk in refs.chunks(POPULARITY_BATCH) {
                values.extend(p.track_popularity(chunk, Priority::Background).await?);
            }
            Ok::<_, Upstream>(values)
        }
        .boxed()
    })
    .await;
    if w.provider.is_none() {
        return match w.failed {
            Some(e) => Err(e.to_string()),
            None => Ok(()),
        };
    }
    let (items, scores): (Vec<i32>, Vec<f32>) = rows
        .iter()
        .zip(w.items)
        .filter_map(|(r, v)| Some((r.item, v?)))
        .unzip();
    sqlx::query(
        r#"UPDATE track_details td SET popularity = t.score
           FROM UNNEST($1::int[], $2::float4[]) AS t(item, score) WHERE td."itemId" = t.item"#,
    )
    .bind(&items)
    .bind(&scores)
    .execute(&st.db)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

async fn rows(db: &PgPool, media: i32) -> sqlx::Result<Vec<Row>> {
    sqlx::query_as(
        r#"SELECT i.id AS item, i.title, m.title AS album, td."durationMs" AS duration,
             td."recordingMbid"::text AS recording, td.isrc,
             COALESCE(
               (SELECT string_agg(p.name, ', ' ORDER BY c.position) FROM item_credits c
                  JOIN persons p ON p.id = c."personId" WHERE c."itemId" = i.id AND c.role = 'artist'),
               (SELECT string_agg(p.name, ', ' ORDER BY c.position) FROM media_credits c
                  JOIN persons p ON p.id = c."personId" WHERE c."mediaId" = m.id AND c.role = 'artist')) AS artist
           FROM items i JOIN media m ON m.id = i."mediaId" AND m.type = 'album'
             JOIN track_details td ON td."itemId" = i.id
           WHERE m.id = $1 AND td."orphanedAt" IS NULL
           ORDER BY i.id"#,
    )
    .bind(media)
    .fetch_all(db)
    .await
}
