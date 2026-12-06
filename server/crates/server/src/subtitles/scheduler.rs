//! The `SubtitleSearch` and `SubtitleUpgrade` passes and their 6 h tick (`subtitles.md` rules 34-43, 55).
use super::{
    embedded,
    files::{self, MediaCtx},
    model::{self, Row},
    ocr,
    service::{self, Search},
    sync::{episode_of, progress_subject},
};
use crate::sync::MutexExt;
use crate::{http::AppError, settings, state::AppState};
use fliks_domain::subtitle_flags::{
    Flags, LanguageItem, Servable, has_covering_sub, is_ocr_supported_codec,
    matches_requested_flags, prefers_hearing_impaired,
};
use serde_json::Value;
use std::sync::Mutex;

const SEARCH_CRON: &str = "0 0-23/6 * * *";

#[derive(Debug, Clone)]
struct Opts {
    min_score: f64,
    auto_sync: bool,
    burn_in_covers: bool,
    /// A manual search: its auto-sync is queued apart from the search task, so the route answers once the
    /// subtitles are saved.
    detach_sync: bool,
}

async fn setting(st: &AppState, key: &str) -> Option<String> {
    settings::text(&st.db, key).await.ok().flatten()
}

async fn resolve_opts(st: &AppState) -> Opts {
    Opts {
        min_score: settings::number(&st.db, "subtitle_min_score", 70.0).await,
        auto_sync: setting(st, "subtitle_auto_sync").await.as_deref() == Some("true"),
        burn_in_covers: setting(st, "subtitle_burn_in_covers_language")
            .await
            .as_deref()
            == Some("true"),
        detach_sync: false,
    }
}

async fn queue_auto_sync(st: &AppState, subtitle: i32, detached: bool) {
    if !detached {
        return crate::ingest::post_import::follow_up(st, vec![subtitle]).await;
    }
    let new = crate::tasks::NewTask::new("SubtitleAutoSync")
        .payload(serde_json::json!({"subtitleId": subtitle}))
        .origin(crate::tasks::Origin::new(crate::tasks::OriginKind::Library));
    if let Err(e) = crate::tasks::enqueue(st, new).await {
        tracing::warn!("Auto-sync of subtitle #{subtitle} not queued: {e}");
    }
}

/// `String(err)` of the error.
fn err_string(e: &AppError) -> String {
    let name = match e.status().as_u16() {
        400 => "BadRequestException",
        404 => "NotFoundException",
        409 => "ConflictException",
        _ => "Error",
    };
    format!("{name}: {}", e.text())
}

/// A file with its episode, as the passes read it.
#[derive(Debug, Clone)]
struct FileEp {
    file: files::FileRow,
    episode: Option<(i32, i32, i32, Option<String>)>,
}

async fn file_with_episode(st: &AppState, f: files::FileRow) -> FileEp {
    let episode = match f.episode_id {
        Some(e) => episode_of(st, e).await,
        None => None,
    };
    FileEp { file: f, episode }
}

async fn language_items(st: &AppState, media: &MediaCtx) -> Vec<LanguageItem> {
    let Some(id) = media.language_profile_id else {
        return vec![];
    };
    let v: Option<Value> =
        sqlx::query_scalar(r#"SELECT "subtitleLanguages" FROM language_profiles WHERE id = $1"#)
            .bind(id)
            .fetch_optional(&st.db)
            .await
            .ok()
            .flatten();
    // Item by item: one malformed entry does not hide the others.
    v.and_then(|v| v.as_array().cloned())
        .into_iter()
        .flatten()
        .filter_map(|i| serde_json::from_value(i).ok())
        .collect()
}

fn servable(rows: &[Row]) -> Vec<Servable<'_>> {
    rows.iter()
        .map(|r| Servable {
            language: &r.language,
            forced: r.forced,
            hearing_impaired: r.hearing_impaired,
            codec: r.codec.as_deref(),
            status: Some(&r.status),
        })
        .collect()
}

/// The file name without its last extension.
pub fn base_name(rel: &str) -> String {
    let last = rel.rsplit('/').next().unwrap_or(rel);
    last[..last.len() - fliks_domain::subtitle_name::ext(last).len()].to_owned()
}

fn tag(ep: &Option<(i32, i32, i32, Option<String>)>) -> String {
    ep.as_ref()
        .map_or(String::new(), |(_, s, e, _)| format!(" S{s:02}E{e:02}"))
}

async fn do_search_missing(
    st: &AppState,
    media: &MediaCtx,
    f: &FileEp,
    opts: &Opts,
) -> Vec<String> {
    let langs = language_items(st, media).await;
    if langs.is_empty() {
        return vec![];
    }
    let existing = model::of_file(&st.db, f.file.id).await.unwrap_or_default();
    let (season, episode) = f.episode.as_ref().map_or((None, None), |(_, s, e, _)| {
        (Some(i64::from(*s)), Some(i64::from(*e)))
    });
    let mut downloaded = vec![];
    for item in &langs {
        let sv = servable(&existing);
        if has_covering_sub(&sv, item, false) {
            continue;
        }
        if try_ocr_first(st, &existing, item).await {
            downloaded.push(item.iso_code.clone());
            continue;
        }
        if opts.burn_in_covers && has_covering_sub(&sv, item, true) {
            continue;
        }
        let tag = tag(&f.episode);
        let one = async {
            let req = Search {
                query: super::providers::Query {
                    imdb_id: media.imdb_id.clone().filter(|i| !i.is_empty()),
                    tmdb_id: media.tmdb_id.map(i64::from),
                    title: media.title.clone(),
                    year: media.year,
                    season,
                    episode,
                    language: item.iso_code.clone(),
                    moviehash: f.file.osdb_hash.clone(),
                },
                video_release_name: Some(base_name(&f.file.relative_path)),
                forced: item.request_flags().forced,
                hi_mode: item.request_flags().hearing_impaired_mode,
            };
            let results = service::search(st, &req).await?;
            let Some(best) = results.iter().find(|r| r.candidate.score >= opts.min_score) else {
                return Ok::<Option<(String, f64)>, AppError>(None);
            };
            let saved =
                service::download(st, media.id, f.file.id, f.file.episode_id, &best.candidate)
                    .await?;
            if opts.auto_sync {
                queue_auto_sync(st, saved.inserted.id, opts.detach_sync).await;
            }
            Ok(Some((
                best.candidate.provider_name.clone(),
                best.candidate.score,
            )))
        };
        match one.await {
            Ok(Some((provider, score))) => {
                crate::notifications::dispatch(
                    &st.db,
                    "subtitle.downloaded",
                    crate::notifications::payload!({"title": media.title, "language": item.iso_code, "provider": provider, "score": score as i64}),
                );
                crate::media_servers::dispatch_detached(st, "subtitle.downloaded");
                downloaded.push(item.iso_code.clone());
                tracing::info!(
                    "SubtitleSearch: downloaded {} sub for \"{}\"{tag} (score: {score})",
                    item.iso_code,
                    media.title
                );
            }
            Ok(None) => {}
            Err(e) => {
                let text = err_string(&e);
                tracing::warn!(
                    "SubtitleSearch: failed for \"{}\"{tag} [{}]: {text}",
                    media.title,
                    item.iso_code
                );
                crate::notifications::dispatch(
                    &st.db,
                    "subtitle.failed",
                    crate::notifications::payload!({"title": media.title, "language": item.iso_code, "error": text}),
                );
            }
        }
    }
    downloaded
}

/// OCR of an embedded image track in preference to a provider download (rule 37).
async fn try_ocr_first(st: &AppState, existing: &[Row], item: &LanguageItem) -> bool {
    if setting(st, "subtitle_ocr_burn_in_auto").await.as_deref() != Some("true") {
        return false;
    }
    if item.iso_code.is_empty() || item.iso_code == "und" {
        return false;
    }
    let req = item.request_flags();
    let matches = |s: &&Row| {
        s.language == item.iso_code
            && matches_requested_flags(
                Flags {
                    forced: s.forced,
                    hearing_impaired: s.hearing_impaired,
                },
                req,
            )
    };
    let runs: Vec<&Row> = existing
        .iter()
        .filter(matches)
        .filter(|s| s.provider_type == "ocr")
        .collect();
    if runs.iter().any(|s| s.status != "failed") {
        return true;
    }
    if !runs.is_empty() {
        return false;
    }
    let cands: Vec<&Row> = existing
        .iter()
        .filter(matches)
        .filter(|s| {
            is_ocr_supported_codec(s.codec.as_deref())
                && s.stream_index.is_some()
                && s.status != "failed"
        })
        .collect();
    let want_hi = prefers_hearing_impaired(req);
    let Some(image) = cands
        .iter()
        .find(|s| s.hearing_impaired == want_hi)
        .or(cands.first())
    else {
        return false;
    };
    match ocr::start(st, image.id, Some(&item.iso_code), true).await {
        Ok(_) => true,
        Err(e) => {
            tracing::warn!(
                "SubtitleOcr: OCR-first failed for {}: {}",
                item.iso_code,
                err_string(&e)
            );
            false
        }
    }
}

/// The manual "search missing" of one file, run as a task and awaited; ignores `subtitle_auto_search`.
pub async fn search_missing_for_media(st: &AppState, media_id: i32, file_id: i32) -> Vec<String> {
    let Ok(Some(media)) = files::load_media_of(&st.db, media_id, Some(file_id)).await else {
        return vec![];
    };
    let Ok(Some(file)) = files::file_by_id(&st.db, file_id).await else {
        return vec![];
    };
    if file.media_id != media_id {
        return vec![];
    }
    let f = file_with_episode(st, file).await;
    let new = search_task(&media, &f, true).origin(crate::tasks::Origin::manual(None));
    let Ok(queued) = crate::tasks::enqueue(st, new).await else {
        return vec![];
    };
    let Ok(ended) = crate::tasks::wait_for(st, queued.id).await else {
        return vec![];
    };
    ended
        .result
        .as_ref()
        .and_then(|r| serde_json::from_value(r["downloaded"].clone()).ok())
        .unwrap_or_default()
}

/// The `SubtitleSearchFile` task of one file; `manual` ignores `subtitle_auto_search`.
fn search_task(media: &MediaCtx, f: &FileEp, manual: bool) -> crate::tasks::NewTask {
    let subject = serde_json::to_value(progress_subject(media, f.episode.clone())).ok();
    let new = crate::tasks::NewTask::new("SubtitleSearchFile")
        .media(media.id, Some(f.file.id))
        .payload(serde_json::json!({"fileId": f.file.id, "mediaId": media.id, "manual": manual}));
    match subject {
        Some(s) => new.subject(s),
        None => new,
    }
}

/// The `SubtitleSearchFile` task body: embedded tracks first, then the gap-filling of rules 36 and 42.
pub async fn search_file_task(
    ctx: crate::tasks::TaskCtx,
) -> Result<Option<serde_json::Value>, crate::tasks::TaskError> {
    let st = &ctx.st;
    let (Some(media_id), Some(file_id)) = (ctx.row.media_id, ctx.row.media_file_id) else {
        return Err(crate::tasks::TaskError::Failed(
            "search without a file".into(),
        ));
    };
    let episode_id: Option<i32> = sqlx::query_scalar(
        r#"SELECT "episodeId" FROM media_file_items WHERE "mediaFileId" = $1 LIMIT 1"#,
    )
    .bind(file_id)
    .fetch_optional(&st.db)
    .await?
    .flatten();
    embedded::detect_and_store(st, media_id, file_id, episode_id).await;
    let manual = ctx.row.payload["manual"].as_bool().unwrap_or(false);
    if !manual && setting(st, "subtitle_auto_search").await.as_deref() == Some("false") {
        return Ok(None);
    }
    let Ok(Some(media)) = files::load_media_of(&st.db, media_id, Some(file_id)).await else {
        return Ok(None);
    };
    let Ok(Some(file)) = files::file_by_id(&st.db, file_id).await else {
        return Ok(None);
    };
    if file.media_id != media_id {
        return Ok(None);
    }
    let mut opts = resolve_opts(st).await;
    opts.detach_sync = manual;
    let f = file_with_episode(st, file).await;
    let downloaded = do_search_missing(st, &media, &f, &opts).await;
    Ok(Some(serde_json::json!({ "downloaded": downloaded })))
}

/// The scheduled and triggered `SubtitleSearch` pass.
pub async fn search_missing(st: &AppState) -> Result<(), String> {
    if setting(st, "subtitle_auto_search").await.as_deref() == Some("false") {
        return Ok(());
    }
    let mut last = 0;
    loop {
        let batch = files::media_batch(&st.db, last, 50)
            .await
            .map_err(|e| e.to_string())?;
        let Some(tail) = batch.last() else {
            return Ok(());
        };
        last = tail.id;
        for media in &batch {
            let mfiles = files::files_of_media(&st.db, media.id)
                .await
                .map_err(|e| e.to_string())?;
            for file in mfiles {
                let f = file_with_episode(st, file).await;
                let new = search_task(media, &f, false).origin(crate::tasks::Origin::scheduled());
                let new = match crate::tasks::current() {
                    Some(parent) => new.parent(parent),
                    None => new,
                };
                crate::tasks::enqueue(st, new)
                    .await
                    .map_err(|e| e.to_string())?;
            }
        }
    }
}

/// The scheduled and triggered `SubtitleUpgrade` pass (rule 39).
pub async fn upgrade(st: &AppState) -> Result<(), String> {
    let sql = |e: sqlx::Error| e.to_string();
    if setting(st, "subtitle_auto_search").await.as_deref() == Some("false") {
        return Ok(());
    }
    let threshold = settings::number(&st.db, "subtitle_upgrade_threshold", 90.0).await;
    let opts = resolve_opts(st).await;
    let mut last = 0;
    loop {
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {} FROM subtitle_files WHERE score::float8 < $1 AND status::text <> 'failed' AND locked = false AND id > $2 ORDER BY id ASC LIMIT 100",
            model::COLS
        )))
        .bind(threshold)
        .bind(last)
        .fetch_all(&st.db)
        .await
        .map_err(sql)?;
        let Some(tail) = rows.last() else {
            return Ok(());
        };
        last = tail.id;
        upgrade_batch(st, &rows, &opts).await?;
    }
}

async fn upgrade_batch(st: &AppState, rows: &[Row], opts: &Opts) -> Result<(), String> {
    let sql = |e: sqlx::Error| e.to_string();
    let mut medias: std::collections::HashMap<i32, (MediaCtx, Vec<LanguageItem>)> =
        Default::default();
    let mut missing: std::collections::HashMap<i32, bool> = Default::default();
    for r in rows {
        let (mid, Some(fid)) = (r.media_id, r.media_file_id) else {
            continue;
        };
        if !medias.contains_key(&mid)
            && let Some(m) = files::load_media(&st.db, mid).await.map_err(sql)?
        {
            let items = language_items(st, &m).await;
            medias.insert(mid, (m, items));
        }
        if let (false, Some((_, items))) = (missing.contains_key(&fid), medias.get(&mid)) {
            let subs = model::of_file(&st.db, fid).await.map_err(sql)?;
            let present: std::collections::HashSet<&str> = subs
                .iter()
                .filter(|s| s.status != "failed")
                .map(|s| s.language.as_str())
                .collect();
            missing.insert(
                fid,
                items.iter().any(|l| !present.contains(l.iso_code.as_str())),
            );
        }
    }
    for sub in rows {
        let (mid, Some(fid)) = (sub.media_id, sub.media_file_id) else {
            continue;
        };
        let Some((media, items)) = medias.get(&mid) else {
            continue;
        };
        let flags = Flags {
            forced: sub.forced,
            hearing_impaired: sub.hearing_impaired,
        };
        let Some(item) = items.iter().find(|l| {
            l.iso_code == sub.language && matches_requested_flags(flags, l.request_flags())
        }) else {
            continue;
        };
        if missing.get(&fid).copied().unwrap_or(false) {
            continue;
        }
        let Some(file) = files::file_by_id(&st.db, fid).await.map_err(sql)? else {
            continue;
        };
        let f = file_with_episode(st, file).await;
        let one = async {
            let (season, episode) = f.episode.as_ref().map_or((None, None), |(_, s, e, _)| {
                (Some(i64::from(*s)), Some(i64::from(*e)))
            });
            let req = Search {
                query: super::providers::Query {
                    imdb_id: media.imdb_id.clone().filter(|i| !i.is_empty()),
                    tmdb_id: media.tmdb_id.map(i64::from),
                    title: media.title.clone(),
                    year: media.year,
                    season,
                    episode,
                    language: sub.language.clone(),
                    moviehash: f.file.osdb_hash.clone(),
                },
                video_release_name: Some(base_name(&f.file.relative_path)),
                forced: item.request_flags().forced,
                hi_mode: item.request_flags().hearing_impaired_mode,
            };
            let results = service::search(st, &req).await?;
            let better = results
                .iter()
                .filter(|r| !sub.hash_matched || r.candidate.hash_matched == Some(true))
                .find(|r| r.candidate.score > f64::from(sub.score));
            let Some(better) = better else {
                return Ok::<Option<(String, f64)>, AppError>(None);
            };
            let up = service::upgrade(st, sub.id, Some(&better.candidate)).await?;
            if opts.auto_sync {
                queue_auto_sync(st, up.inserted.id, opts.detach_sync).await;
            }
            Ok(Some((
                better.candidate.provider_name.clone(),
                better.candidate.score,
            )))
        };
        match one.await {
            Ok(Some((provider, new))) => {
                crate::notifications::dispatch(
                    &st.db,
                    "subtitle.upgraded",
                    crate::notifications::payload!({"title": media.title, "language": sub.language, "oldScore": sub.score, "newScore": new.round() as i64, "provider": provider}),
                );
                crate::media_servers::dispatch_detached(st, "subtitle.upgraded");
                tracing::info!(
                    "SubtitleUpgrade: upgraded {} for \"{}\"{} ({} -> {new})",
                    sub.language,
                    media.title,
                    tag(&f.episode),
                    sub.score
                );
            }
            Ok(None) => {}
            Err(e) => tracing::warn!(
                "SubtitleUpgrade: failed for sub #{}: {}",
                sub.id,
                err_string(&e)
            ),
        }
    }
    Ok(())
}

/// The 6 h tick: each due pass is queued as a task, ignored while the previous one is active.
pub fn spawn_tick(st: &AppState) {
    let last = std::sync::Arc::new(Mutex::new((0i64, 0i64)));
    let st = st.clone();
    let tz = crate::jobs::server_tz();
    crate::jobs::spawn_cron(SEARCH_CRON, tz, chrono::Utc::now, move || {
        let (st, last) = (st.clone(), last.clone());
        tokio::spawn(async move { tick(&st, &last).await });
    });
}

pub(crate) async fn tick(st: &AppState, last: &Mutex<(i64, i64)>) {
    let now = chrono::Utc::now().timestamp_millis();
    let search_interval =
        settings::number(&st.db, "subtitle_search_interval", 360.0).await * 60_000.0;
    let upgrade_interval =
        settings::number(&st.db, "subtitle_upgrade_interval", 720.0).await * 60_000.0;
    let (ls, lu) = *last.lock_clean();
    if (now - ls) as f64 >= search_interval && crate::jobs::tick(st, "SubtitleSearch").await {
        last.lock_clean().0 = now;
    }
    if (now - lu) as f64 >= upgrade_interval && crate::jobs::tick(st, "SubtitleUpgrade").await {
        last.lock_clean().1 = now;
    }
}
