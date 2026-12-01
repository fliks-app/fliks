//! The import follow-ups as tasks (`ingest.md` rules 34-37): `Enrich` per file, `Settle` per media, and the
//! detached work an import used to spawn. They are children of the task that is running when they are enqueued.
use super::fsx;
use crate::{
    events::{Num, SseEvent, Subject},
    metadata::service::Details,
    state::AppState,
    sync::MutexExt,
    tasks::{self, NewTask, Origin, OriginKind, TaskCtx, TaskError, band},
};
use fliks_domain::{external_id::Namespace, media::kind::MediaKind};
use fliks_engine_core::api::{JobPriority, MediaInfo, VideoStreamInfo};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc, time::Duration};

const KIND: &str = "PostImportEnrich";
pub const SETTLE: Duration = Duration::from_secs(60);
/// How long a value handed to a task waits for it.
const HANDOFF_TTL: Duration = Duration::from_secs(600);

/// A value an enqueuer hands to the body of the task it enqueued, too big or too live for the payload.
/// ponytail: in memory, lost on restart; the kinds using it fail on restart.
pub struct Handoff<T>(
    Arc<std::sync::Mutex<HashMap<i64, Arc<T>>>>,
    Arc<tokio::sync::Notify>,
);

impl<T> Default for Handoff<T> {
    fn default() -> Self {
        Self(Arc::default(), Arc::default())
    }
}

impl<T: Send + Sync + 'static> Handoff<T> {
    pub fn put(&self, key: i64, value: T) {
        self.0.lock_clean().insert(key, Arc::new(value));
        self.1.notify_waiters();
        let map = self.0.clone();
        tokio::spawn(async move {
            tokio::time::sleep(HANDOFF_TTL).await;
            map.lock_clean().remove(&key);
        });
    }

    pub fn get(&self, key: i64) -> Option<Arc<T>> {
        self.0.lock_clean().get(&key).cloned()
    }

    /// The value once it is put: the body of its task may end long after (its children run on).
    pub async fn wait(&self, key: i64) -> Arc<T> {
        loop {
            let arrived = self.1.notified();
            if let Some(v) = self.get(key) {
                return v;
            }
            arrived.await;
        }
    }

    pub fn take(&self, key: i64) -> Option<Arc<T>> {
        self.0.lock_clean().remove(&key)
    }
}

/// The task a follow-up hangs under, else a root of the library.
fn under(new: NewTask) -> NewTask {
    match tasks::current() {
        Some(p) => new.parent(p),
        None => new.origin(Origin::new(OriginKind::Library)),
    }
}

/// Enriched files of the current backlog, for the legacy `task.progress` of `PostImportEnrich`.
#[derive(Default)]
pub struct Queue {
    counts: std::sync::Mutex<(u64, u64)>,
}

fn progress(st: &AppState, done: u64, total: u64, subject: Option<Subject>) {
    st.hub.emit_task(SseEvent::TaskProgress {
        command: KIND.into(),
        current: Num(done as f64),
        total: Num(total as f64),
        message: subject.as_ref().map(Subject::format).unwrap_or_default(),
        subject,
    });
}

impl Queue {
    pub async fn enqueue(&self, st: &AppState, file_id: i32) -> Option<i64> {
        self.push(st, file_id, false).await
    }

    pub async fn enqueue_bulk(&self, st: &AppState, ids: &[i32]) {
        for &id in ids {
            self.push(st, id, true).await;
        }
    }

    async fn push(&self, st: &AppState, file_id: i32, bulk: bool) -> Option<i64> {
        let media: Option<i32> =
            sqlx::query_scalar(r#"SELECT "mediaId" FROM media_files WHERE id = $1"#)
                .bind(file_id)
                .fetch_optional(&st.db)
                .await
                .ok()
                .flatten();
        let media = media?;
        let subject = file_subject(st, file_id).await;
        let mut new = under(
            NewTask::new("Enrich")
                .media(media, Some(file_id))
                .payload(json!({"fileId": file_id, "mediaId": media, "bulk": bulk})),
        );
        if let Some(s) = subject.as_ref().and_then(|s| serde_json::to_value(s).ok()) {
            new = new.subject(s);
        }
        if bulk {
            new = new.priority(band::BACKGROUND);
            if tasks::current().is_none() {
                new = new.origin(Origin::system());
            }
        }
        match tasks::enqueue(st, new).await {
            Ok(q) => {
                if !q.joined {
                    let (done, total) = {
                        let mut c = self.counts.lock_clean();
                        c.1 += 1;
                        *c
                    };
                    progress(st, done, total, None);
                }
                Some(q.id)
            }
            Err(e) => {
                tracing::warn!("Post-import enrich of file #{file_id} not queued: {e}");
                None
            }
        }
    }

    /// No enrichment of this process's backlog is left.
    pub fn is_idle(&self) -> bool {
        let c = self.counts.lock_clean();
        c.0 >= c.1
    }

    fn started(&self) -> (u64, u64) {
        *self.counts.lock_clean()
    }

    fn finished(&self, st: &AppState) {
        let (done, total) = {
            let mut c = self.counts.lock_clean();
            c.0 += 1;
            let out = *c;
            if c.0 >= c.1 {
                *c = (0, 0);
            }
            out
        };
        progress(st, done, total, None);
    }
}

async fn file_subject(st: &AppState, id: i32) -> Option<Subject> {
    crate::events::subject::for_file(&st.db, id)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("Post-import subject of file #{id} failed: {e}");
            None
        })
}

/// The absolute path of a file row, contained in its library root; `None` when it cannot be.
pub async fn file_path(
    st: &AppState,
    id: i32,
) -> Result<Option<(std::path::PathBuf, Option<MediaInfo>)>, sqlx::Error> {
    let Some(r) = sqlx::query!(
        r#"SELECT f."relativePath" AS rel, f."streamInfo" AS info, lf.path AS folder
           FROM media_files f JOIN library_folders lf ON lf.id = f."folderId"
           WHERE f.id = $1"#,
        id
    )
    .fetch_optional(&st.db)
    .await?
    else {
        return Ok(None);
    };
    let resolved = (|| {
        let root = fsx::Root::open(&r.folder).ok()?;
        let p = root.path().join(fsx::safe_rel(&r.rel)?);
        root.contains(&p, false).then_some(p)
    })();
    let info = r.info.and_then(|v| serde_json::from_value(v).ok());
    Ok(resolved.map(|p| (p, info)))
}

/// The `Enrich` body: the probe, then the follow-ups that run whatever it returned.
pub async fn enrich_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let st = &ctx.st;
    let id = ctx
        .row
        .media_file_id
        .ok_or_else(|| TaskError::Failed("enrich without a file".into()))?;
    let bulk = ctx.row.payload["bulk"].as_bool().unwrap_or(false);
    let subject = file_subject(st, id).await;
    let book = subject
        .as_ref()
        .is_some_and(|s| s.media_type.is_some_and(super::registers));
    let (done, total) = st.ingest.queue.started();
    progress(st, done, total, subject);
    let out = enrich(st, id, bulk, ctx.row.id).await;
    if !book && let Some(media) = ctx.row.media_id {
        let mut search = NewTask::new("SubtitleSearchFile")
            .media(media, Some(id))
            .payload(json!({"fileId": id, "mediaId": media}))
            .parent(ctx.row.id);
        if let Some(subject) = ctx.row.subject.clone() {
            search = search.subject(subject);
        }
        if let Err(e) = tasks::enqueue(st, search).await {
            tracing::warn!("Subtitle search of file #{id} not queued: {e}");
        }
        if !bulk {
            let fill = NewTask::new("ArtworkFill")
                .media(media, None)
                .payload(json!({"mediaId": media}))
                .parent(ctx.row.id);
            if let Err(e) = tasks::enqueue(st, fill).await {
                tracing::warn!("Artwork of media #{media} not queued: {e}");
            }
        }
    }
    let retries = tasks::kinds::lookup("Enrich").map_or(0, |k| k.retry_delays.len());
    if out.is_ok() || usize::try_from(ctx.row.attempt).is_ok_and(|a| a >= retries) {
        st.ingest.queue.finished(st);
    }
    out.map(|()| None).map_err(TaskError::Failed)
}

/// `finalizeImportedFile` (rule 50): crop and the OpenSubtitles hash from one engine probe, then
/// the source scan while the new bytes are still in the page cache (not for the bulk backlog).
async fn enrich(st: &AppState, id: i32, bulk: bool, task: i64) -> Result<(), String> {
    let Some((path, info)) = file_path(st, id).await.map_err(|e| e.to_string())? else {
        return Err("no contained path".into());
    };
    // An `image` file has no video or audio job.
    let comic = sqlx::query_scalar!(
        r#"SELECT m.type = 'comic' AS "comic!" FROM media_files f JOIN media m ON m.id = f."mediaId" WHERE f.id = $1"#,
        id
    )
    .fetch_optional(&st.db)
    .await
    .map_err(|e| e.to_string())?
    .unwrap_or(false);
    if comic {
        return Ok(());
    }
    // An audio file's cover is stored by the settle of its media.
    let name = super::library::file_name(&path);
    if super::books::classify(&name).is_some() || super::music::is_music_file(&name) {
        return Ok(());
    }
    let video = info.as_ref().is_some_and(|i| !i.video.is_empty());
    let probed = super::probe_hashed(st, &path, video).await?;
    let (hash, size) = probed.moviehash.unzip();
    sqlx::query!(
        r#"UPDATE media_files SET "osdbHash" = $2, "osdbBytesize" = $3 WHERE id = $1"#,
        id,
        hash,
        size
    )
    .execute(&st.db)
    .await
    .map_err(|e| e.to_string())?;
    let Some(mut info) = info.filter(|_| video) else {
        return Ok(());
    };
    let p = probed.info.video.first();
    store_crop(&st.db, id, p).await.map_err(|e| e.to_string())?;
    info.video[0].crop = p.and_then(|v| v.crop.clone());
    info.video[0].crop_stable = p.and_then(|v| v.crop_stable);
    if !bulk {
        crate::stream::schedule_under(
            st,
            id,
            &path,
            Some(info),
            band::PROGRAMME,
            Origin::new(OriginKind::Library),
            Some(task),
        )
        .await;
    }
    Ok(())
}

/// Writes only `video[0].crop` and `cropStable` (absent when unknown, as serialised): the rest may have moved.
pub(super) async fn store_crop(
    db: &sqlx::PgPool,
    id: i32,
    probed: Option<&VideoStreamInfo>,
) -> sqlx::Result<()> {
    let crop = serde_json::json!(probed.and_then(|v| v.crop.as_ref()));
    let stable = serde_json::json!(probed.and_then(|v| v.crop_stable));
    sqlx::query!(
        r#"UPDATE media_files SET "streamInfo" = jsonb_set("streamInfo", '{video,0}',
             ("streamInfo"->'video'->0) - 'crop' - 'cropStable'
               || jsonb_strip_nulls(jsonb_build_object('crop', $2::jsonb, 'cropStable', $3::jsonb)))
           WHERE id = $1 AND jsonb_array_length("streamInfo"->'video') > 0"#,
        id,
        crop,
        stable
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Per-media settle, re-armed by each import of the media (rule 37): a task whose `notBefore` moves later.
#[derive(Default)]
pub struct Settle;

impl Settle {
    /// Queues the media's settle after its enrichments; a settle already queued moves under the current task.
    pub async fn schedule(&self, st: &AppState, media_id: i32) {
        let media_type: Option<String> = sqlx::query_scalar("SELECT type FROM media WHERE id = $1")
            .bind(media_id)
            .fetch_optional(&st.db)
            .await
            .ok()
            .flatten();
        let enriching: Vec<i64> = sqlx::query_scalar(
            r#"SELECT id FROM tasks WHERE kind = 'Enrich' AND "mediaId" = $1
               AND state IN ('queued', 'running', 'paused')"#,
        )
        .bind(media_id)
        .fetch_all(&st.db)
        .await
        .unwrap_or_default();
        let at = chrono::Utc::now() + SETTLE;
        let mut new = under(
            NewTask::new("Settle")
                .media(media_id, None)
                .payload(json!({"mediaId": media_id, "mediaType": media_type}))
                .not_before(at),
        );
        for e in enriching {
            new = new.after(e);
        }
        let parent = tasks::current();
        match tasks::enqueue(st, new).await {
            Ok(q) if q.joined => {
                if let Some(p) = parent
                    && let Err(e) = reparent(st, q.id, p).await
                {
                    tracing::warn!("Settle of media #{media_id} not moved under task {p}: {e}");
                }
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("Settle of media #{media_id} not queued: {e}"),
        }
    }

    /// Whether a settle of the media is already waiting.
    pub async fn pending(&self, st: &AppState, media_id: i32) -> bool {
        sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM tasks WHERE kind = 'Settle' AND "mediaId" = $1 AND state = 'queued')"#,
        )
        .bind(media_id)
        .fetch_one(&st.db)
        .await
        .unwrap_or(false)
    }
}

/// Moves a queued task, with its descendants, under `parent` (D3: a re-armed settle follows the later import).
async fn reparent(st: &AppState, id: i64, parent: i64) -> sqlx::Result<()> {
    let mut tx = st.db.begin().await?;
    let root: i64 = sqlx::query_scalar(r#"SELECT "rootId" FROM tasks WHERE id = $1"#)
        .bind(parent)
        .fetch_one(&mut *tx)
        .await?;
    let moved = sqlx::query(
        r#"UPDATE tasks SET "parentId" = $2 WHERE id = $1 AND state = 'queued'
           AND "parentId" IS DISTINCT FROM $2 AND id <> $2"#,
    )
    .bind(id)
    .bind(parent)
    .execute(&mut *tx)
    .await?;
    if moved.rows_affected() > 0 {
        sqlx::query(
            r#"WITH RECURSIVE d AS (SELECT id FROM tasks WHERE id = $1
                 UNION ALL SELECT t.id FROM tasks t JOIN d ON t."parentId" = d.id)
               UPDATE tasks SET "rootId" = $2 WHERE id IN (SELECT id FROM d)"#,
        )
        .bind(id)
        .bind(root)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

/// The `Settle` body: today's settle, its jobs enqueued as children.
pub async fn settle_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let media_id = ctx
        .row
        .media_id
        .ok_or_else(|| TaskError::Failed("settle without a media".into()))?;
    let st = &ctx.st;
    let began: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT now()").fetch_one(&st.db).await?;
    if settle(st, media_id, ctx.row.id).await {
        sqlx::query(r#"UPDATE media SET "settledAt" = $2 WHERE id = $1"#)
            .bind(media_id)
            .bind(began)
            .execute(&st.db)
            .await?;
    }
    Ok(None)
}

/// False when the settle asked to run again (a transient identification failure).
async fn settle(st: &AppState, media_id: i32, task: i64) -> bool {
    let book = sqlx::query_scalar!(r#"SELECT type FROM media WHERE id = $1"#, media_id)
        .fetch_optional(&st.db)
        .await
        .ok()
        .flatten()
        .and_then(|t| MediaKind::parse(&t));
    match book {
        Some(MediaKind::Book) => return super::books::settled(st, media_id).await,
        Some(MediaKind::Album) => {
            super::music::settled(st, media_id).await;
            return true;
        }
        Some(MediaKind::Podcast) => return true,
        Some(MediaKind::Comic) => {
            if let Err(e) = crate::media::service::fields::merge_unmatched(st, media_id).await {
                tracing::warn!("Post-import[comic #{media_id}]: file merge failed: {e}");
            }
            return true;
        }
        _ => {
            if let Err(e) = crate::media::service::fields::merge_unmatched(st, media_id).await {
                tracing::warn!("Post-import[media #{media_id}]: file merge failed: {e}");
            }
        }
    }
    let ids = sqlx::query_scalar!(
        r#"SELECT id FROM media_files WHERE "mediaId" = $1 ORDER BY id"#,
        media_id
    )
    .fetch_all(&st.db)
    .await
    .unwrap_or_default();
    // A job that starts now rewrites the file and the commit requeues its sprites.
    let mut immediate = std::collections::HashSet::new();
    for &id in &ids {
        match crate::queue::queue_new(st, id).await {
            Ok(q) if q.outcome == crate::queue::Outcome::Queued && starts_now(st, id).await => {
                immediate.insert(id);
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(
                "Post-import[media #{media_id}]: optimize queueing of file #{id} failed: {e}"
            ),
        }
    }
    for id in ids {
        if !immediate.contains(&id) {
            sprite_under(st, id, task).await;
        }
    }
    if let Err(e) = crate::markers::auto_detect_missing(st, media_id, Some(task)).await {
        tracing::warn!("Post-import[media #{media_id}]: marker detection failed: {e}");
    }
    true
}

/// The file's seek sprite as a child of `task`, when the import setting asks for sprites.
async fn sprite_under(st: &AppState, id: i32, task: i64) {
    if !super::setting_on(&st.db, "sprites_auto_generate_on_import")
        .await
        .unwrap_or(true)
    {
        return;
    }
    let origin = Origin::new(OriginKind::Library);
    if let Err(e) =
        crate::stream::enqueue_sprite(st, id, false, band::PROGRAMME, origin, Some(task)).await
    {
        tracing::warn!("sprite of file #{id} failed: {e:?}");
    }
}

/// Asks the engine for the seek sprites of a file (it answers a cached sheet at once), when the import setting asks for them.
pub(crate) async fn sprite_if_missing(st: &AppState, id: i32) {
    if !super::setting_on(&st.db, "sprites_auto_generate_on_import")
        .await
        .unwrap_or(true)
    {
        return;
    }
    if let Err(e) = crate::stream::sprite_file(st, id, false, JobPriority::Low, None).await {
        tracing::warn!("sprite of file #{id} failed: {e:?}");
    }
}

/// Every file of the media without a scan of its current bytes gets one (a manual rescan).
pub async fn scan_sources(st: &AppState, media_id: i32) {
    let ids = sqlx::query_scalar!(
        r#"SELECT id FROM media_files WHERE "mediaId" = $1 ORDER BY id"#,
        media_id
    )
    .fetch_all(&st.db)
    .await
    .unwrap_or_default();
    for id in ids {
        if let Err(e) = crate::stream::scan_file(st, id, JobPriority::Low).await {
            tracing::warn!("Source scan failed for file #{id}: {e:?}");
        }
    }
}

/// Whether the file's queued job may start at once (its profile has no minimum age).
pub(crate) async fn starts_now(st: &AppState, file_id: i32) -> bool {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT "notBefore" <= now() FROM tasks WHERE "mediaFileId" = $1 AND state = 'queued' AND kind = 'optimize'"#,
    )
    .bind(file_id)
    .fetch_optional(&st.db)
    .await
    .ok()
    .flatten()
    .unwrap_or(false)
}

/// A season's id, its episode stills and its poster URL.
pub type SeasonArt = (i32, Vec<(i32, String)>, Option<String>);

/// The provider's images of a fresh import, handed to its `MediaImages` task.
pub struct FreshArtwork {
    pub details: Details,
    pub seasons: Vec<SeasonArt>,
}

/// The provider's credits of a fresh import, handed to its `MediaCredits` task.
pub struct Credits {
    pub kind: MediaKind,
    pub provider: Namespace,
    pub details: Details,
}

/// Queues the image downloads of a media just imported from a provider.
pub async fn queue_images(st: &AppState, media: i32, provider: Namespace, art: FreshArtwork) {
    st.ingest.images.put(i64::from(media), art);
    let new = under(
        NewTask::new("MediaImages")
            .media(media, None)
            .payload(json!({"mediaId": media, "provider": provider.as_str()})),
    )
    .origin(Origin::system());
    if let Err(e) = tasks::enqueue(st, new).await {
        tracing::warn!("Images of media #{media} not queued: {e}");
    }
}

/// Queues the cast and crew persistence of a media just imported from a provider.
pub async fn queue_credits(st: &AppState, media: i32, credits: Credits) {
    let provider = credits.provider.as_str().to_owned();
    st.ingest.credits.put(i64::from(media), credits);
    let new = under(
        NewTask::new("MediaCredits")
            .media(media, None)
            .payload(json!({"mediaId": media, "provider": provider})),
    )
    .origin(Origin::system());
    if let Err(e) = tasks::enqueue(st, new).await {
        tracing::warn!("Credits of media #{media} not queued: {e}");
    }
}

fn media_of(ctx: &TaskCtx) -> Result<i32, TaskError> {
    ctx.row
        .media_id
        .ok_or_else(|| TaskError::Failed(format!("task {} has no media", ctx.row.id)))
}

pub async fn images_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    use crate::media::service::refresh;
    let id = media_of(&ctx)?;
    let Some(art) = ctx.st.ingest.images.take(i64::from(id)) else {
        return Err(TaskError::Failed(
            "tasks.error.interrupted_by_restart".into(),
        ));
    };
    refresh::download_media_images(&ctx.st, id, &art.details, &[]).await;
    for (sid, stills, poster) in art.seasons.iter().cloned() {
        refresh::download_season_images(&ctx.st, sid, stills, poster).await;
    }
    crate::media::write::artwork::auto::fill(
        &ctx.st,
        id,
        crate::media::write::artwork::auto::When::Refresh,
    )
    .await;
    Ok(None)
}

pub async fn credits_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let id = media_of(&ctx)?;
    let Some(c) = ctx.st.ingest.credits.take(i64::from(id)) else {
        return Err(TaskError::Failed(
            "tasks.error.interrupted_by_restart".into(),
        ));
    };
    crate::metadata::service::persist_credits(&ctx.st, id, c.kind, c.provider, &c.details, &[])
        .await
        .map_err(|e| TaskError::Failed(format!("cast/metadata persist failed: {e}")))?;
    Ok(None)
}

pub async fn artwork_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    use crate::media::write::artwork::auto::{When, fill};
    fill(&ctx.st, media_of(&ctx)?, When::Import).await;
    Ok(None)
}

/// Auto-syncs a subtitle an import carried over to the new file.
pub async fn auto_sync_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let id = ctx.row.payload["subtitleId"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or_else(|| TaskError::Failed("sync without a subtitle".into()))?;
    let o = crate::subtitles::sync::Options {
        automatic: true,
        ..Default::default()
    };
    crate::subtitles::sync::do_sync(&ctx.st, id, &o)
        .await
        .map(|()| None)
        .map_err(TaskError::Failed)
}

/// What an import leaves to do: enrich each new file, settle the media, sync the carried subtitles.
pub async fn follow_up(st: &AppState, media_id: i32, files: &[i32], carried: Vec<i32>) {
    for &f in files {
        st.ingest.queue.enqueue(st, f).await;
    }
    st.ingest.settle.schedule(st, media_id).await;
    for id in carried {
        let sync = under(NewTask::new("SubtitleAutoSync").payload(json!({"subtitleId": id})));
        if let Err(e) = tasks::enqueue(st, sync).await {
            tracing::warn!("Auto-sync of carried subtitle #{id} not queued: {e}");
        }
    }
}

/// The `Import` body: a plugin call or one title of a library import.
pub async fn import_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    match ctx.row.payload["source"].as_str() {
        Some("plugin") => crate::plugins::ingest::task(&ctx).await,
        Some("library") => super::disk::import_item_task(&ctx).await,
        _ => Err(TaskError::Failed("import without a source".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_backlog_counts_until_every_file_ended() {
        let q = Queue::default();
        assert!(q.is_idle());
        q.counts.lock_clean().1 = 2;
        assert!(!q.is_idle());
        q.counts.lock_clean().0 = 2;
        assert!(q.is_idle());
    }

    #[tokio::test]
    async fn a_handoff_is_read_then_taken() {
        let h = Handoff::<u8>::default();
        h.put(1, 7);
        assert_eq!(h.get(1).as_deref(), Some(&7));
        assert!(h.take(1).is_some());
        assert!(h.get(1).is_none());
    }
}
