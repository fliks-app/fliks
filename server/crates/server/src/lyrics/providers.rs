//! Provider orchestration, negative cache, the `LyricsSearch` sweep and write-back (`docs/spec/music.md` rules 68-70).
use super::store::{self, New};
use crate::{
    metadata::{LyricsHit, LyricsQuery, MetadataProvider},
    settings,
    state::AppState,
    tasks::{self, NewTask},
};
use fliks_domain::{
    lyrics::{self, Format, Parsed, Sync},
    metadata::limiter::Priority,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
};
use tokio::io::AsyncWriteExt;

/// Minutes between two scheduled sweeps.
pub const INTERVAL_KEY: &str = "lyrics.search_interval";
pub const DEFAULT_INTERVAL_MINUTES: f64 = 360.0;

/// The available lyrics providers in `lyrics.provider_order`, less those of `lyrics.disabled_providers`.
async fn providers(st: &AppState) -> Vec<Arc<dyn MetadataProvider>> {
    st.metadata
        .capable(
            &st.db,
            "lyrics.provider_order",
            "lyrics.disabled_providers",
            |p| p.has_lyrics(),
        )
        .await
}

#[derive(sqlx::FromRow)]
struct Facts {
    title: Option<String>,
    album: String,
    artist: Option<String>,
    duration: Option<i32>,
    recording: Option<String>,
    isrc: Option<String>,
}

async fn facts(st: &AppState, item: i32) -> sqlx::Result<Option<Facts>> {
    sqlx::query_as(
        r#"SELECT i.title, m.title AS album, td."durationMs" AS duration, td."recordingMbid"::text AS recording,
             td.isrc,
             COALESCE(
               (SELECT string_agg(p.name, ', ' ORDER BY c.position) FROM item_credits c
                  JOIN persons p ON p.id = c."personId" WHERE c."itemId" = i.id AND c.role = 'artist'),
               (SELECT string_agg(p.name, ', ' ORDER BY c.position) FROM media_credits c
                  JOIN persons p ON p.id = c."personId" WHERE c."mediaId" = m.id AND c.role = 'artist')) AS artist
           FROM items i JOIN media m ON m.id = i."mediaId" AND m.type = 'album'
             JOIN track_details td ON td."itemId" = i.id
           WHERE i.id = $1"#,
    )
    .bind(item)
    .fetch_optional(&st.db)
    .await
}

/// A miss or an instrumental answer still waiting for its retry; a miss of another plugin version is not.
async fn lookup_fresh(st: &AppState, item: i32, p: &dyn MetadataProvider) -> bool {
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM lyrics_lookups WHERE "itemId" = $1 AND provider = $2
             AND status <> 'found' AND "retryAt" > now() AND (status <> 'miss' OR "providerVersion" = $3))"#,
    )
    .bind(item)
    .bind(p.id().as_str())
    .bind(p.version())
    .fetch_one(&st.db)
    .await
    .unwrap_or(false)
}

/// At most one warn a minute for the whole fetcher: a provider that is down fails every track.
fn warn_provider(ns: &str, e: &dyn std::fmt::Display) {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if now.saturating_sub(LAST.load(std::sync::atomic::Ordering::Relaxed)) >= 60 {
        LAST.store(now, std::sync::atomic::Ordering::Relaxed);
        tracing::warn!("lyrics provider {ns}: {e}");
    } else {
        tracing::debug!("lyrics provider {ns}: {e}");
    }
}

/// A miss is retried after 1 day, then 7, then 30; the count restarts with a new plugin version.
async fn record(st: &AppState, item: i32, p: &dyn MetadataProvider, status: &str) {
    if let Err(e) = sqlx::query(
        r#"INSERT INTO lyrics_lookups AS k ("itemId", provider, status, "providerVersion", "retryAt")
           VALUES ($1, $2, $3, $4, now() + make_interval(days => CASE WHEN $3 = 'miss' THEN 1 ELSE 30 END))
           ON CONFLICT ("itemId", provider) DO UPDATE SET status = EXCLUDED.status, "checkedAt" = now(),
             "providerVersion" = EXCLUDED."providerVersion",
             attempts = CASE WHEN EXCLUDED.status = 'miss' AND k.status = 'miss'
                 AND k."providerVersion" = EXCLUDED."providerVersion" THEN k.attempts + 1 ELSE 1 END,
             "retryAt" = CASE WHEN EXCLUDED.status = 'miss' AND k.status = 'miss'
                 AND k."providerVersion" = EXCLUDED."providerVersion"
               THEN now() + make_interval(days => CASE k.attempts WHEN 1 THEN 7 ELSE 30 END)
               ELSE EXCLUDED."retryAt" END"#,
    )
    .bind(item)
    .bind(p.id().as_str())
    .bind(status)
    .bind(p.version())
    .execute(&st.db)
    .await
    {
        tracing::warn!("lyrics lookup of track #{item} not recorded: {e}");
    }
}

/// Asks the providers for one track until one gives a synced document (a plain one is kept as the fallback).
/// `force` ignores the negative cache and an existing synced document.
pub async fn fetch(
    st: &AppState,
    item: i32,
    force: bool,
    priority: Priority,
) -> Result<(), String> {
    if !force
        && store::has_synced_main(&st.db, item)
            .await
            .map_err(|e| e.to_string())?
    {
        return Ok(());
    }
    let Some(f) = facts(st, item).await.map_err(|e| e.to_string())? else {
        return Ok(());
    };
    let (Some(title), Some(artist)) = (f.title.clone(), f.artist.clone()) else {
        // Recorded as a miss so the sweep backs off.
        for p in providers(st).await {
            record(st, item, p.as_ref(), "miss").await;
        }
        return Ok(());
    };
    let q = LyricsQuery {
        title,
        artist,
        album: Some(f.album).filter(|a| !a.is_empty()),
        duration_ms: f.duration.and_then(|d| u32::try_from(d).ok()),
        recording_id: f.recording,
        isrc: f.isrc,
        language: None,
    };
    let mut fallback: Option<(Arc<dyn MetadataProvider>, LyricsHit, Parsed)> = None;
    for p in providers(st).await {
        let ns = p.id().as_str().to_owned();
        if !force && lookup_fresh(st, item, p.as_ref()).await {
            continue;
        }
        let hit = match p.fetch_lyrics(&q, priority).await {
            Ok(h) => h,
            Err(e) => {
                warn_provider(&ns, &e);
                continue;
            }
        };
        let Some(hit) = hit else {
            record(st, item, p.as_ref(), "miss").await;
            continue;
        };
        if hit.instrumental {
            record(st, item, p.as_ref(), "instrumental").await;
            return Ok(());
        }
        let parsed = Format::parse(&hit.format)
            .ok_or("unknown format")
            .and_then(|f| lyrics::parse(f, &hit.document).map_err(|_| "unreadable"));
        let Ok(parsed) = parsed else {
            tracing::warn!("lyrics provider {ns} answered a document that does not parse");
            continue;
        };
        if parsed.sync == Sync::None {
            fallback.get_or_insert((p, hit, parsed));
            continue;
        }
        return stored(st, item, p.as_ref(), &hit, &parsed).await;
    }
    match fallback {
        Some((p, hit, parsed)) => stored(st, item, p.as_ref(), &hit, &parsed).await,
        None => Ok(()),
    }
}

/// Keeps the hit and caches it as `found`; a hit that cannot be stored is cached as a `miss`, not retried at once.
async fn stored(
    st: &AppState,
    item: i32,
    p: &dyn MetadataProvider,
    hit: &LyricsHit,
    parsed: &Parsed,
) -> Result<(), String> {
    let r = keep(st, item, p.id().as_str(), hit, parsed).await;
    record(st, item, p, if r.is_ok() { "found" } else { "miss" }).await;
    r
}

async fn keep(
    st: &AppState,
    item: i32,
    ns: &str,
    hit: &LyricsHit,
    parsed: &Parsed,
) -> Result<(), String> {
    let source = format!("provider:{ns}");
    let lang = hit
        .lang
        .as_deref()
        .and_then(lyrics::lang_code)
        .or_else(|| parsed.lang.clone())
        .unwrap_or_else(|| "und".into());
    let file: Option<(i32, Option<i32>)> = sqlx::query_as(
        r#"SELECT ip."mediaFileId", td."durationMs" FROM item_parts ip
           JOIN track_details td ON td."itemId" = ip."itemId"
           WHERE ip."itemId" = $1 ORDER BY ip.version DESC, ip.position LIMIT 1"#,
    )
    .bind(item)
    .fetch_optional(&st.db)
    .await
    .map_err(|e| e.to_string())?;
    let id = store::upsert(
        &st.db,
        &New {
            item,
            file: file.map(|f| f.0),
            kind: "main",
            lang: &lang,
            source: &source,
            source_ref: hit.source_ref.as_deref(),
            parsed,
            raw: Some(&hit.document),
            duration_ms: file.and_then(|f| f.1),
            reviewed: false,
        },
    )
    .await
    .map_err(|e| e.to_string())?;
    write_back(st, id).await;
    Ok(())
}

/// Rule 70: the row next to its file when the setting asks for it, never over an existing sidecar.
pub async fn write_back(st: &AppState, id: i32) {
    if !settings::flag(&st.db, "lyrics.write_back", false).await {
        return;
    }
    let Ok(Some(row)) = store::get(&st.db, id).await else {
        return;
    };
    if row.kind != "main" || !(row.source == "user" || row.source.starts_with("provider:")) {
        return;
    }
    let path: Option<(String, String)> = sqlx::query_as(
        r#"SELECT lf.path, mf."relativePath" FROM lyrics l JOIN media_files mf ON mf.id = l."mediaFileId"
           JOIN library_folders lf ON lf.id = mf."folderId" WHERE l.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await
    .ok()
    .flatten();
    let Some((folder, rel)) = path else { return };
    let audio = PathBuf::from(folder).join(rel);
    let sync = Sync::parse(&row.sync).unwrap_or_default();
    let (ext, body) = match sync {
        Sync::Word => ("elrc", lyrics::to_lrc(&row.doc.0, row.offset_ms, true)),
        Sync::Line => ("lrc", lyrics::to_lrc(&row.doc.0, row.offset_ms, false)),
        Sync::None => (
            "txt",
            row.doc
                .0
                .lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    };
    let Some(dir) = audio.parent() else { return };
    let order = super::discover::sidecar_order(st).await;
    let listing = super::discover::listing(dir).await;
    if super::discover::candidates(&audio, &listing, &order)
        .iter()
        .any(|(lang, _)| *lang == row.lang)
    {
        return;
    }
    // A language the discovery would not read back from a file name is not written.
    let infix = match row.lang.as_str() {
        "und" => String::new(),
        l => match lyrics::lang_infix(l) {
            Some(l) => format!(".{l}"),
            None => return,
        },
    };
    let Some(stem) = audio.file_stem() else {
        return;
    };
    let target = dir.join(format!("{}{infix}.{ext}", stem.to_string_lossy()));
    let mut file = match tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .await
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return,
        Err(e) => {
            tracing::warn!("lyrics not written to \"{}\": {e}", target.display());
            return;
        }
    };
    if let Err(e) = file.write_all(body.as_bytes()).await {
        tracing::warn!("lyrics not written to \"{}\": {e}", target.display());
    }
}

/// Rule 69: the tracks of `media` (every album when `None`) with a file, no synced main document and a provider
/// due to be asked, queued for the fetch worker.
pub async fn enqueue_missing(st: &AppState, media: Option<i32>) {
    if !settings::flag(&st.db, "lyrics.auto_fetch", true).await {
        return;
    }
    let (ns, versions): (Vec<String>, Vec<String>) = providers(st)
        .await
        .iter()
        .map(|p| (p.id().as_str().to_owned(), p.version().to_owned()))
        .unzip();
    if ns.is_empty() {
        return;
    }
    let items: Vec<i32> = sqlx::query_scalar(
        r#"SELECT i.id FROM items i JOIN media m ON m.id = i."mediaId" AND m.type = 'album'
           WHERE ($1::int IS NULL OR i."mediaId" = $1)
             AND EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = i.id)
             AND NOT EXISTS (SELECT 1 FROM lyrics l WHERE l."itemId" = i.id AND l.kind = 'main' AND l.sync <> 'none' AND l.source <> 'generated')
             AND EXISTS (SELECT 1 FROM unnest($2::text[], $3::text[]) AS p(ns, version) WHERE NOT EXISTS (
               SELECT 1 FROM lyrics_lookups k WHERE k."itemId" = i.id AND k.provider = p.ns
                 AND k."retryAt" > now() AND (k.status <> 'miss' OR k."providerVersion" = p.version)))
           ORDER BY i.id"#,
    )
    .bind(media)
    .bind(&ns)
    .bind(&versions)
    .fetch_all(&st.db)
    .await
    .unwrap_or_else(|e| {
        tracing::warn!("lyrics sweep found no tracks: {e}");
        vec![]
    });
    for track in items {
        let new = NewTask::new("LyricsFetch").payload(serde_json::json!({ "trackId": track }));
        if let Err(e) = tasks::enqueue(st, new).await {
            tracing::warn!("lyrics of track #{track} not queued: {e}");
        }
    }
}

/// The hourly tick: `LyricsSearch` is queued once `lyrics.search_interval` has passed since the last one.
pub fn spawn_tick(st: &AppState) {
    let last = Arc::new(AtomicI64::new(0));
    let st = st.clone();
    crate::jobs::spawn_cron(
        "0 * * * *",
        crate::jobs::server_tz(),
        chrono::Utc::now,
        move || {
            let (st, last) = (st.clone(), last.clone());
            tokio::spawn(async move { tick(&st, &last).await });
        },
    );
}

async fn tick(st: &AppState, last: &AtomicI64) {
    let now = chrono::Utc::now().timestamp_millis();
    let minutes = settings::number(&st.db, INTERVAL_KEY, DEFAULT_INTERVAL_MINUTES).await;
    // A minute of slack: the previous tick fired a few ms after its own hour mark.
    if (now - last.load(Ordering::Relaxed)) as f64 >= (minutes - 1.0) * 60_000.0
        && crate::jobs::tick(st, "LyricsSearch").await
    {
        last.store(now, Ordering::Relaxed);
    }
}
