//! Every image that can fill a slot: the provider lists, the file's picture, sidecar art and a frame.
use super::{
    capture,
    slot::{Held, Level, Slot},
};
use crate::{
    http::AppError,
    images::keys::Ring,
    media::field_sources,
    metadata::{ImageCandidate, library_language},
    state::AppState,
};
use fliks_domain::{
    external_id::Namespace, media::kind::MediaKind, metadata::language::Resolved,
    metadata::limiter::Priority, plugins::image_ref::is_reference,
};
use fliks_engine_core::api::JobPriority;
use futures_util::future::join_all;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

/// Where the picture of a candidate comes from.
#[derive(Clone)]
pub(crate) enum Pick {
    Url(String),
    Embedded(i32),
    Sidecar(PathBuf),
    Frame(i32),
}

pub(crate) struct Cand {
    pub id: String,
    pub origin: &'static str,
    pub source: String,
    pub language: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub score: Option<f64>,
    pub pick: Pick,
}

impl Cand {
    pub fn json(&self, slot: &Slot, ring: &Ring) -> Value {
        let preview = match &self.pick {
            Pick::Url(u) if !is_reference(u) => format!("{}?size=thumb", ring.wrap(u)),
            _ => format!(
                "/api/{}/{}/images/{}/candidates/{}/preview",
                slot.level.segment(),
                slot.id,
                slot.name,
                self.id
            ),
        };
        json!({
            "id": self.id, "previewUrl": preview, "source": self.source, "language": self.language,
            "width": self.width, "height": self.height, "score": self.score, "origin": self.origin,
        })
    }

    fn area(&self) -> u64 {
        u64::from(self.width.unwrap_or(0)) * u64::from(self.height.unwrap_or(0))
    }
}

fn url_id(url: &str) -> String {
    Sha256::digest(url.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The ids the providers hold for the slot's media or person.
async fn held(st: &AppState, slot: &Slot) -> Result<Vec<Held>, AppError> {
    if let Some(media) = slot.media {
        let rows: Vec<(String, String)> = sqlx::query_as(
            r#"SELECT provider, value FROM media_external_ids WHERE "mediaId" = $1"#,
        )
        .bind(media)
        .fetch_all(&st.db)
        .await?;
        return Ok(rows
            .into_iter()
            .filter_map(|(p, value)| {
                Some(Held {
                    ns: Namespace::parse(&p)?,
                    value,
                    kind: slot.kind,
                })
            })
            .collect());
    }
    let p = crate::persons::service::find(&st.db, slot.id).await?;
    let mut out = vec![];
    if let (Some(ns), Some(id)) = (p.provider.as_deref().and_then(Namespace::parse), p.tmdb_id) {
        out.push(Held {
            ns,
            value: id.to_string(),
            kind: MediaKind::Movie,
        });
    }
    if let Some(mbid) = p.musicbrainz {
        out.push(Held {
            ns: Namespace::MUSICBRAINZ,
            value: mbid,
            kind: MediaKind::Album,
        });
    }
    Ok(out)
}

/// The metadata language of the slot's media: its library's, else the server's.
pub(super) async fn language(st: &AppState, slot: &Slot) -> Result<Resolved, AppError> {
    Ok(match slot.media {
        Some(media) => {
            let library: i32 = sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
                .bind(media)
                .fetch_one(&st.db)
                .await?;
            library_language(st, library).await?
        }
        None => st.metadata.lang.resolve(None).await?,
    })
}

async fn from_providers(st: &AppState, slot: &Slot) -> Result<Vec<Cand>, AppError> {
    let lang = language(st, slot).await?;
    let mut held = held(st, slot).await?;
    let order = st.metadata.order(slot.kind);
    // A provider with no stored id (fanart.tv) is found through an id the media does hold.
    if slot.media.is_some() {
        let known: Vec<(Namespace, String)> =
            held.iter().map(|h| (h.ns, h.value.clone())).collect();
        let lookups = order
            .iter()
            .filter(|ns| !known.iter().any(|(k, _)| k == *ns))
            .filter_map(|ns| {
                let p = st
                    .metadata
                    .get(*ns)
                    .filter(|p| p.available() && p.has_images(slot.kind))?;
                let (known, lang) = (&known, &lang);
                Some(async move {
                    for (source, value) in known {
                        if let Ok(Some(id)) = p
                            .find_by_kind(*source, value, slot.kind, lang, Priority::Interactive)
                            .await
                        {
                            return Some(Held {
                                ns: *ns,
                                value: id,
                                kind: slot.kind,
                            });
                        }
                    }
                    None
                })
            });
        held.extend(join_all(lookups).await.into_iter().flatten());
    }
    held.sort_by_key(|h| order.iter().position(|o| *o == h.ns));
    let lang = &lang;
    let calls = held.into_iter().filter_map(|h| {
        let p = st
            .metadata
            .get(h.ns)
            .filter(|p| p.available() && p.has_images(h.kind))?;
        let scope = slot.scope;
        Some(async move {
            let got = p
                .images(h.kind, &h.value, scope, lang, Priority::Interactive)
                .await;
            (h.ns, got)
        })
    });
    let mut out: Vec<Cand> = vec![];
    for (ns, got) in join_all(calls).await {
        let list: Vec<ImageCandidate> = match got {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!("images of {}: {e:?}", ns.as_str());
                continue;
            }
        };
        for c in list.into_iter().filter(|c| slot.accept.contains(&c.slot)) {
            let id = url_id(&c.url);
            if out.iter().any(|o| o.id == id) {
                continue;
            }
            out.push(Cand {
                id,
                origin: "provider",
                source: ns.as_str().to_owned(),
                language: c.language,
                width: c.width,
                height: c.height,
                score: c.score,
                pick: Pick::Url(c.url),
            });
        }
    }
    Ok(out)
}

/// The sidecar art of the media's group (`ingest.md` rule 68), read-only.
async fn sidecar(st: &AppState, slot: &Slot) -> Option<Cand> {
    let (Level::Media, Some(media)) = (slot.level, slot.media) else {
        return None;
    };
    let art = crate::ingest::record::artwork_of(st, media).await?;
    let found = match slot.name {
        "poster" => art.poster,
        "fanart" => art.fanart,
        _ => art.logo,
    }?;
    Some(Cand {
        id: "file".to_owned(),
        origin: "file",
        source: "file".to_owned(),
        language: None,
        width: None,
        height: None,
        score: None,
        pick: Pick::Sidecar(found),
    })
}

/// Provider candidates first, then the file's picture, its sidecar art and a frame; best first.
pub(crate) async fn list(st: &AppState, slot: &Slot) -> Result<Vec<Cand>, AppError> {
    let mut out = from_providers(st, slot).await?;
    if let Some(&(file, width, height)) = slot.covers.first()
        && st
            .engine
            .job_applies("Cover", fliks_engine_core::api::MediaFamily::Video)
            .await
    {
        out.push(Cand {
            id: "embedded".to_owned(),
            origin: "embedded",
            source: "file".to_owned(),
            language: None,
            width,
            height,
            score: None,
            pick: Pick::Embedded(file),
        });
    }
    out.extend(sidecar(st, slot).await);
    if let Some(file) = slot.capture.filter(|_| capture::can_frame(st)) {
        out.push(Cand {
            id: "capture".to_owned(),
            origin: "capture",
            source: "file".to_owned(),
            language: None,
            width: None,
            height: None,
            score: None,
            pick: Pick::Frame(file),
        });
    }
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.area().cmp(&a.area()))
    });
    Ok(out)
}

/// The slot's current image: its URL, where it came from and whether a refresh may replace it.
pub(crate) async fn current(st: &AppState, slot: &Slot) -> Result<Value, AppError> {
    let (source, locked): (Option<String>, bool) = match (slot.field, slot.owner, slot.media) {
        (Some(field), _, Some(media)) => sqlx::query_as(
            r#"SELECT provider, locked FROM media_field_sources WHERE "mediaId" = $1 AND field = $2"#,
        )
        .bind(media)
        .bind(field.as_str())
        .fetch_optional(&st.db)
        .await?
        .unwrap_or((None, false)),
        (_, Some(owner), _) => (
            None,
            field_sources::locked_names(&st.db, owner, slot.id)
                .await?
                .iter()
                .any(|n| n == slot.column),
        ),
        _ => (None, false),
    };
    let ring = st.image_keys.ring().await;
    Ok(json!({
        "url": ring.wrap_opt(slot.current.as_deref().filter(|u| !u.is_empty())),
        "source": source, "locked": locked,
    }))
}

/// A frame, the embedded picture or a plugin's reference for a preview or a pick, read at the attended priority.
pub(crate) async fn bytes(st: &AppState, pick: &Pick) -> Result<Option<Vec<u8>>, String> {
    match pick {
        Pick::Url(u) if is_reference(u) => st.images.reference_bytes(u).await.map(Some),
        Pick::Url(_) => Ok(None),
        Pick::Embedded(file) => capture::embedded(st, *file, JobPriority::High).await,
        Pick::Sidecar(path) => tokio::fs::read(path)
            .await
            .map(Some)
            .map_err(|e| e.to_string()),
        Pick::Frame(file) => capture::frame(st, *file, None, JobPriority::High)
            .await
            .map(Some),
    }
}
