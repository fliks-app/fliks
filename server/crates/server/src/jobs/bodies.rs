//! The job bodies of the scheduler family: a bulk body enqueues one child task per item, in chunks.
use crate::{
    events::Subject,
    ingest::rescan::PROBE_VERSION,
    markers,
    state::AppState,
    stream,
    system::backup,
    tasks::{NewTask, TaskCtx, TaskError, band},
};
use chrono::{DateTime, NaiveDate, Utc};
use fliks_domain::{external_id::Namespace, media::kind::MediaKind, refresh};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use std::collections::HashSet;

type Outcome = Result<(), String>;
type Done = Result<Option<Value>, TaskError>;

/// Children enqueued per chunk; the body checks for a stop between two.
const CHUNK: usize = 500;

/// Runs the task's job to its end; an `Ok(Some(_))` becomes the task's `result`.
pub async fn run_task(ctx: TaskCtx) -> Done {
    let st = &ctx.st;
    let failed = TaskError::Failed;
    match ctx.row.kind.as_str() {
        "Backup" => {
            let prune = ctx.row.payload["prune"].as_bool() != Some(false);
            let made = backup_job(st, prune).await.map_err(failed)?;
            Ok(Some(json!({ "backup": made })))
        }
        "UpdatePlugins" => crate::plugins::sources::update_plugins(st)
            .await
            .map_err(failed),
        "RefreshMetadata" => refresh_metadata(&ctx).await,
        "RefreshMissingMetadata" => refresh_missing(&ctx).await,
        "RescanAll" => rescan(&ctx, sqlx::query_as(ALL_MEDIA)).await,
        "RescanMissingFiles" => {
            let select = sqlx::query_as(MISSING_FILES).bind(MediaKind::seasonal_names());
            rescan(&ctx, select).await
        }
        super::names::STALE_PROBES => rescan(&ctx, stale_probes()).await,
        "GenerateSprites" => sprites(&ctx, true).await,
        "GenerateMissingSprites" => sprites(&ctx, false).await,
        "DetectMarkers" => detect_markers(&ctx, false).await,
        "DetectMissingMarkers" => detect_markers(&ctx, true).await,
        name => run_unit(st, name).await.map(|()| None).map_err(failed),
    }
}

async fn run_unit(st: &AppState, name: &str) -> Outcome {
    match name {
        super::names::FILL_IMAGES => crate::media::write::artwork::auto::sweep(st).await,
        super::names::RATINGS_BACKFILL => crate::metadata::ratings::backfill(st).await,
        "SubtitleSearch" => crate::subtitles::scheduler::search_missing(st).await,
        "SubtitleUpgrade" => crate::subtitles::scheduler::upgrade(st).await,
        "LyricsSearch" => {
            crate::lyrics::providers::enqueue_missing(st, None).await;
            Ok(())
        }
        "AcquisitionSweep" => {
            st.plugins.sweep(st, None).await;
            Ok(())
        }
        "LiveTvSourceRefresh" => crate::livetv::jobs::refresh_sources(st).await,
        "LiveTvGuideRefresh" => crate::livetv::jobs::refresh_guides(st).await,
        "LiveTvGuidePrune" => crate::livetv::jobs::prune_guide(st).await,
        "MediaCleanup" => crate::cleanup::run(st).await,
        "FollowRefresh" => crate::wanted::refresh_follows(st).await,
        "PodcastRefresh" => crate::metadata::podcasts::refresh::run(st).await,
        "RefreshPluginSources" => {
            crate::plugins::sources::refresh_all(st, false).await;
            Ok(())
        }
        _ => Err(format!("unknown job {name}")),
    }
}

/// The keys (`key_sql` over the row) of the children of `kind` an earlier run of the body enqueued.
async fn enqueued(ctx: &TaskCtx, kind: &str, key_sql: &str) -> Result<HashSet<i64>, TaskError> {
    let sql =
        format!(r#"SELECT ({key_sql})::bigint FROM tasks WHERE "parentId" = $1 AND kind = $2"#);
    let keys: Vec<Option<i64>> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(ctx.row.id)
        .bind(kind)
        .fetch_all(&ctx.st.db)
        .await?;
    Ok(keys.into_iter().flatten().collect())
}

/// A child under a bulk root; an item another task already holds becomes a `skipped` child, so the
/// root's count still reaches its total.
pub async fn enqueue_item(ctx: &TaskCtx, mut new: NewTask) -> Result<(), TaskError> {
    new.origin = new.origin.unlisted();
    let held = ctx.enqueue_child(new.clone()).await?.joined;
    if held {
        skipped_child(ctx, &new).await?;
    }
    Ok(())
}

/// The ended child an item active elsewhere leaves under `ctx`'s root.
pub async fn skipped_child(ctx: &TaskCtx, new: &NewTask) -> Result<(), TaskError> {
    let lane = crate::tasks::kinds::lookup(&new.kind)
        .map_or_else(|| new.kind.clone(), |k| (k.lane)(&new.kind, &new.payload));
    sqlx::query(
        r#"INSERT INTO tasks (id, "parentId", "rootId", kind, lane, payload, "mediaId", "mediaFileId", subject,
             state, priority, position, exempt, "originKind", "originUserId", "originRef", "startedAt", "endedAt")
           SELECT s.id, p.id, p."rootId", $2, $3, $4, $5, $6, $7, 'skipped', $8, s.id, p.exempt,
             p."originKind", p."originUserId", COALESCE(p."originRef", '{}') || '{"unlisted": true}', now(), now()
           FROM tasks p, nextval(pg_get_serial_sequence('tasks', 'id')) AS s(id) WHERE p.id = $1"#,
    )
    .bind(ctx.row.id)
    .bind(&new.kind)
    .bind(lane)
    .bind(&new.payload)
    .bind(new.media_id)
    .bind(new.media_file_id)
    .bind(&new.subject)
    .bind(new.priority.unwrap_or_default())
    .execute(&ctx.st.db)
    .await?;
    Ok(())
}

/// At each chunk boundary: stop when asked, and record that the body still moves.
async fn between_chunks(ctx: &TaskCtx, i: usize, total: usize) -> Result<(), TaskError> {
    if !i.is_multiple_of(CHUNK) {
        return Ok(());
    }
    if ctx.cancel.is_cancelled() {
        return Err(TaskError::Cancelled);
    }
    ctx.reset_recoveries().await?;
    ctx.report(i as u64, Some(total as u64));
    Ok(())
}

/// The body is over: the root now waits for its children.
async fn fanned_out(ctx: &TaskCtx, total: usize) -> Done {
    ctx.set_phase("children").await?;
    tracing::info!("{}: {total} item(s)", ctx.row.kind);
    Ok(Some(json!({ "counts": { "total": total } })))
}

async fn backup_job(st: &AppState, prune: bool) -> Result<backup::Made, String> {
    let dir = backup::dir();
    let made = backup::create(&st.cfg, &st.db, &dir)
        .await
        .map_err(|e| e.to_string())?;
    let pruned = if prune {
        backup::prune(&dir, backup::KEEP, &[".sql", ".dump"])
            .await
            .map_err(|e| e.to_string())?
    } else {
        0
    };
    let mut line = format!("Backup: wrote {} ({} bytes)", made.filename, made.size);
    if !made.plugins_skipped.is_empty() {
        line.push_str(&format!(
            ", left out plugin schemas: {}",
            made.plugins_skipped.join(", ")
        ));
    }
    if pruned > 0 {
        line.push_str(&format!(", pruned {pruned} older backup(s)"));
    }
    if made.plugins_skipped.is_empty() {
        tracing::info!("{line}");
    } else {
        tracing::warn!("{line}");
    }
    Ok(made)
}

fn provider_available(st: &AppState, job: &str) -> bool {
    let set = MediaKind::ALL
        .into_iter()
        .any(|k| st.metadata.resolve(None, k).is_some());
    if !set {
        tracing::warn!("{job}: no metadata provider available");
    }
    set
}

#[derive(FromRow)]
struct MediaRow {
    id: i32,
    title: String,
    #[sqlx(try_from = "String")]
    kind: MediaKind,
    status: String,
    release_date: Option<NaiveDate>,
    year: Option<i32>,
    refreshed_at: Option<DateTime<Utc>>,
    poster: Option<String>,
    overview: Option<String>,
    identified: bool,
    no_seasons: bool,
}

impl MediaRow {
    fn subject(&self) -> Subject {
        Subject::media(self.id, &self.title, Some(self.kind))
    }
}

async fn identified_media(db: &PgPool) -> sqlx::Result<(Vec<MediaRow>, usize)> {
    let all: Vec<MediaRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT m.id, m.title, m."type" AS kind, m.status::text AS status, dates.release_date,
                  m.year, m."metadataRefreshedAt" AS refreshed_at, m."posterUrl" AS poster, m.overview,
                  EXISTS (SELECT 1 FROM media_external_ids x WHERE x."mediaId" = m.id) AS identified,
                  (m."type" = ANY($1) AND NOT EXISTS (SELECT 1 FROM item_groups s WHERE s."mediaId" = m.id)) AS no_seasons
           FROM media m {} WHERE m."type" <> '{}' ORDER BY m.id"#,
        crate::media::details::dates_join("m"),
        MediaKind::Podcast.as_str()
    )))
    .bind(MediaKind::seasonal_names())
    .fetch_all(db)
    .await?;
    let total = all.len();
    Ok((all.into_iter().filter(|m| m.identified).collect(), total))
}

async fn refresh_metadata(ctx: &TaskCtx) -> Done {
    const JOB: &str = "RefreshMetadata";
    let st = &ctx.st;
    if let Err(e) = crate::metadata::prune_snapshots(&st.db).await {
        tracing::warn!("{JOB}: snapshot cleanup failed: {e}");
    }
    if let Err(e) = crate::scene::refresh(st).await {
        tracing::warn!("{JOB}: scene mappings failed: {e}");
    }
    if !provider_available(st, JOB) {
        return fanned_out(ctx, 0).await;
    }
    let (identified, _) = identified_media(&st.db).await?;
    let (now, tz) = (Utc::now(), super::cron::server_tz());
    let due: Vec<_> = identified
        .iter()
        .filter(|m| {
            refresh::is_due(
                &refresh::Row {
                    kind: m.kind,
                    status: &m.status,
                    release_date: m.release_date,
                    year: m.year,
                    refreshed_at: m.refreshed_at,
                },
                now,
                &tz,
            )
        })
        .collect();
    let children = enqueue_children(ctx, &due).await?;
    let persons = enqueue_persons(ctx, children).await?;
    fanned_out(ctx, children + persons).await
}

async fn refresh_missing(ctx: &TaskCtx) -> Done {
    let st = &ctx.st;
    if !provider_available(st, "RefreshMissingMetadata") {
        return fanned_out(ctx, 0).await;
    }
    let before =
        refresh::stale_before(Utc::now(), refresh::STALE_MONTHS, &super::cron::server_tz());
    let (identified, _) = identified_media(&st.db).await?;
    let candidates: Vec<_> = identified
        .iter()
        .filter(|m| {
            refresh::needs_refresh(
                m.poster.as_deref(),
                m.overview.as_deref(),
                m.no_seasons,
                m.refreshed_at,
                before,
            )
        })
        .collect();
    refresh_children(ctx, &candidates).await
}

async fn refresh_children(ctx: &TaskCtx, rows: &[&MediaRow]) -> Done {
    let total = enqueue_children(ctx, rows).await?;
    fanned_out(ctx, total).await
}

/// Persons refreshed per daily run.
// ponytail: fixed cap, the oldest first; a library beyond it is refreshed over several days, raise it or page by cursor if a run must clear them all.
const PERSONS_PER_RUN: i64 = 500;

/// The persons due for a refresh with an id of a served namespace, never refreshed first, then the oldest.
async fn due_persons(
    db: &PgPool,
    namespaces: &[&str],
    limit: i64,
) -> sqlx::Result<Vec<(i32, String)>> {
    sqlx::query_as(
        r#"SELECT p.id, p.name FROM persons p
           WHERE (p."metadataRefreshedAt" IS NULL
                  OR p."metadataRefreshedAt" < now() - make_interval(secs => $1))
             AND EXISTS (SELECT 1 FROM person_external_ids x WHERE x."personId" = p.id
                         AND x.provider = ANY($3))
           ORDER BY p."metadataRefreshedAt" NULLS FIRST, p.id LIMIT $2"#,
    )
    .bind(fliks_domain::persons::REFRESH_AFTER_MS as f64 / 1000.0)
    .bind(limit)
    .bind(namespaces)
    .fetch_all(db)
    .await
}

/// One `RefreshPerson` per person due.
async fn enqueue_persons(ctx: &TaskCtx, children: usize) -> Result<usize, TaskError> {
    let served: Vec<Namespace> = [Namespace::TMDB, Namespace::TVDB, Namespace::MUSICBRAINZ]
        .into_iter()
        .filter(|n| ctx.st.metadata.answers(*n))
        .collect();
    let names: Vec<&str> = served.iter().map(|n| n.as_str()).collect();
    let due = due_persons(&ctx.st.db, &names, PERSONS_PER_RUN).await?;
    let total = due.len();
    let known = enqueued(ctx, "RefreshPerson", r#"("payload"->>'personId')"#).await?;
    for (i, (id, name)) in due
        .iter()
        .filter(|(id, _)| !known.contains(&i64::from(*id)))
        .enumerate()
    {
        between_chunks(ctx, children + i, children + total).await?;
        let new = NewTask::new("RefreshPerson")
            .subject(serde_json::to_value(Subject::titled(name)).unwrap_or_default())
            .payload(json!({ "personId": id }))
            .priority(band::BACKGROUND);
        enqueue_item(ctx, new).await?;
    }
    Ok(total)
}

/// One `RefreshMediaMetadata` per media whose kind has a provider.
async fn enqueue_children(ctx: &TaskCtx, rows: &[&MediaRow]) -> Result<usize, TaskError> {
    let st = &ctx.st;
    let rows: Vec<_> = rows
        .iter()
        .filter(|m| st.metadata.resolve(None, m.kind).is_some())
        .collect();
    let total = rows.len();
    let known = enqueued(ctx, "RefreshMediaMetadata", r#""mediaId""#).await?;
    for (i, m) in rows
        .iter()
        .filter(|m| !known.contains(&i64::from(m.id)))
        .enumerate()
    {
        between_chunks(ctx, i, total).await?;
        let new = NewTask::new("RefreshMediaMetadata")
            .media(m.id, None)
            .subject(serde_json::to_value(m.subject()).unwrap_or_default())
            .payload(json!({ "mediaId": m.id, "bulk": true }))
            .priority(band::BACKGROUND);
        enqueue_item(ctx, new).await?;
    }
    Ok(total)
}

const ALL_MEDIA: &str = r#"SELECT id, title, "type" FROM media ORDER BY id"#;
const MISSING_FILES: &str = r#"SELECT m.id, m.title, m."type" FROM media m JOIN library_default_folders df ON df."libraryId" = m."libraryId"
    WHERE (
        (NOT EXISTS (SELECT 1 FROM media_files f WHERE f."mediaId" = m.id) AND COALESCE(m."folderName", '') <> '')
        OR (m."type" = ANY($1)
            AND EXISTS (SELECT 1 FROM media_files f WHERE f."mediaId" = m.id
                AND NOT EXISTS (SELECT 1 FROM item_parts p WHERE p."mediaFileId" = f.id))))
    ORDER BY m.id"#;

type MediaQuery<'q> =
    sqlx::query::QueryAs<'q, sqlx::Postgres, (i32, String, String), sqlx::postgres::PgArguments>;

/// Video media with a file probed before the current `PROBE_VERSION` or never, or whose saved crop
/// has no rotation.
pub fn stale_probes() -> MediaQuery<'static> {
    sqlx::query_as(
        r#"SELECT m.id, m.title, m."type" FROM media m WHERE m."type" = ANY($1)
             AND EXISTS (SELECT 1 FROM media_files f WHERE f."mediaId" = m.id
               AND (f."probeVersion" IS NULL OR f."probeVersion" < $2
                 OR (f."streamInfo" #>> '{video,0,crop}' IS NOT NULL
                   AND f."streamInfo" #>> '{video,0,rotation}' IS NULL)))
           ORDER BY m.id"#,
    )
    .bind(MediaKind::video_names())
    .bind(PROBE_VERSION)
}

async fn rescan(ctx: &TaskCtx, select: MediaQuery<'_>) -> Done {
    let media = select.fetch_all(&ctx.st.db).await.and_then(|rows| {
        rows.into_iter()
            .map(|(id, title, kind)| Ok((id, title, crate::db::kind(&kind)?)))
            .collect::<sqlx::Result<Vec<_>>>()
    })?;
    let total = media.len();
    let known = enqueued(ctx, "Rescan", r#""mediaId""#).await?;
    for (i, (id, title, kind)) in media
        .iter()
        .filter(|m| !known.contains(&i64::from(m.0)))
        .enumerate()
    {
        between_chunks(ctx, i, total).await?;
        let subject = Subject::media(*id, title, Some(*kind));
        let new = NewTask::new("Rescan")
            .media(*id, None)
            .subject(serde_json::to_value(subject).unwrap_or_default())
            .payload(json!({ "mediaId": id, "force": false, "bulk": true }))
            .priority(band::NORMAL);
        enqueue_item(ctx, new).await?;
    }
    fanned_out(ctx, total).await
}

async fn sprites(ctx: &TaskCtx, force: bool) -> Done {
    let st = &ctx.st;
    let ids: Vec<i32> = sqlx::query_scalar("SELECT id FROM media_files ORDER BY id")
        .fetch_all(&st.db)
        .await?;
    let total = ids.len();
    let known = enqueued(ctx, "GenerateSprite", r#""mediaFileId""#).await?;
    let band = if force {
        band::NORMAL
    } else {
        band::BACKGROUND
    };
    for (i, id) in ids
        .iter()
        .filter(|id| !known.contains(&i64::from(**id)))
        .enumerate()
    {
        between_chunks(ctx, i, total).await?;
        let link = stream::Link::Child(ctx.row.id);
        let queued = stream::enqueue_sprite(st, *id, force, band, ctx.row.origin(), link).await;
        match queued {
            Ok(Some((new, q))) if q.joined => skipped_child(ctx, &new).await?,
            Ok(_) => {}
            Err(e) => tracing::warn!("Sprite not queued for file #{id}: {e:?}"),
        }
    }
    fanned_out(ctx, total).await
}

async fn detect_markers(ctx: &TaskCtx, only_missing: bool) -> Done {
    let seasons = markers::list_seasons_for_scan(&ctx.st, only_missing, None).await?;
    let total = seasons.len();
    let known = enqueued(ctx, "IntroDetection", "payload->>'seasonId'").await?;
    for (i, s) in seasons
        .iter()
        .filter(|s| !known.contains(&i64::from(s.id)))
        .enumerate()
    {
        between_chunks(ctx, i, total).await?;
        markers::enqueue_season(ctx, s.id).await?;
    }
    fanned_out(ctx, total).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrations = false)]
    async fn a_plugin_id_alone_makes_a_media_identified(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO media (id, title, "type") VALUES (1, 'a', 'movie'), (2, 'b', 'movie');
               INSERT INTO provider_namespaces (name, "pluginId", "idPattern", "case", label)
                 VALUES ('org.live:a', 'org.live', '^[0-9]+$', 'preserve', 'A');
               INSERT INTO media_external_ids ("mediaId", kind, provider, value)
                 VALUES (1, 'movie', 'org.live:a', '7');"#,
        )
        .execute(&db)
        .await
        .unwrap();
        let (rows, total) = identified_media(&db).await.unwrap();
        assert_eq!(
            (rows.iter().map(|m| m.id).collect::<Vec<_>>(), total),
            (vec![1], 2)
        );
    }

    #[sqlx::test(migrations = false)]
    async fn stale_probes_are_the_video_media_with_an_old_or_missing_probe(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO media (id, title, "type") VALUES
                 (1, 'a', 'movie'), (2, 'b', 'series'), (3, 'c', 'movie'), (4, 'd', 'comic');
               INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'L', '["movie"]');
               INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');"#,
        )
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            r#"INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality, "probeVersion")
               VALUES (1, 1, 'a', 1, 'x', NULL), (2, 1, 'b', 1, 'x', $1 - 1), (3, 1, 'c', 1, 'x', $1),
                      (4, 1, 'd', 1, 'x', NULL)"#,
        )
        .bind(PROBE_VERSION)
        .execute(&db)
        .await
        .unwrap();
        let ids: Vec<i32> = stale_probes()
            .fetch_all(&db)
            .await
            .unwrap()
            .into_iter()
            .map(|m| m.0)
            .collect();
        assert_eq!(ids, vec![1, 2]);
    }

    #[sqlx::test(migrations = false)]
    async fn a_saved_crop_without_a_rotation_is_read_again_at_boot(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO media (id, title, "type") VALUES (1, 'a', 'movie'), (2, 'b', 'movie'), (3, 'c', 'movie');
               INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'L', '["movie"]');
               INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');"#,
        )
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            r#"INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality, "probeVersion", "streamInfo")
               VALUES (1, 1, 'a', 1, 'x', $1, '{"video": [{"crop": {"height": 800}}]}'),
                      (2, 1, 'b', 1, 'x', $1, '{"video": [{"crop": {"height": 800}, "rotation": 0}]}'),
                      (3, 1, 'c', 1, 'x', $1, '{"video": [{}]}')"#,
        )
        .bind(PROBE_VERSION)
        .execute(&db)
        .await
        .unwrap();
        let due = stale_probes().fetch_all(&db).await.unwrap();
        assert_eq!(due.iter().map(|m| m.0).collect::<Vec<_>>(), vec![1]);
    }
}

#[cfg(test)]
mod person_tests {
    use super::due_persons;
    use sqlx::PgPool;

    #[sqlx::test(migrations = false)]
    async fn the_due_persons_are_the_stale_ones_with_a_provider_id_oldest_first(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO persons (id, name, "metadataRefreshedAt") VALUES
                 (1, 'Fresh', now()), (2, 'Stale', now() - interval '9 days'), (3, 'Never', NULL),
                 (4, 'Oldest', now() - interval '30 days'), (5, 'No id', NULL), (6, 'Book', NULL);
               INSERT INTO person_external_ids ("personId", provider, value) VALUES
                 (1, 'tmdb', '1'), (2, 'tvdb', '2'), (3, 'musicbrainz', '5b11f4ce-a62d-471e-81fc-a69a8278c7da'), (4, 'tmdb', '4'),
                 (6, 'openlibrary', 'OL1A')"#,
        )
        .execute(&db)
        .await
        .unwrap();
        let ids = |rows: Vec<(i32, String)>| rows.into_iter().map(|r| r.0).collect::<Vec<_>>();
        let all = ["tmdb", "tvdb", "musicbrainz"];
        assert_eq!(ids(due_persons(&db, &all, 10).await.unwrap()), [3, 4, 2]);
        assert_eq!(ids(due_persons(&db, &all, 2).await.unwrap()), [3, 4]);
        assert_eq!(ids(due_persons(&db, &["tmdb"], 10).await.unwrap()), [4]);
    }
}
