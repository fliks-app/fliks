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
use std::{collections::HashMap, path::Path, sync::Arc, time::Duration};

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

tokio::task_local! {
    static STOP: tokio_util::sync::CancellationToken;
}

/// Runs `fut` as work a stop can cut short between its steps (see [`stopped`]).
pub async fn stoppable<F: std::future::Future>(
    token: tokio_util::sync::CancellationToken,
    fut: F,
) -> F::Output {
    STOP.scope(token, fut).await
}

/// Whether the task whose body runs this future was stopped: an import checks it before each file it
/// copies, so a copy that started is registered with its follow-ups.
pub fn stopped() -> bool {
    STOP.try_with(|t| t.is_cancelled()).unwrap_or(false)
}

/// The stop token of the task whose body runs this future, for a blocking copy that must honour it.
pub fn stop_token() -> Option<tokio_util::sync::CancellationToken> {
    STOP.try_with(Clone::clone).ok()
}

/// The task a follow-up hangs under, else a root of the library.
fn under(new: NewTask) -> NewTask {
    match tasks::current() {
        Some(p) => new.parent(p),
        None => new.origin(Origin::new(OriginKind::Library)),
    }
}

/// Enqueues in the caller's transaction (D1: an import's follow-ups commit with its files); a unique
/// violation of a concurrent enqueue rolls back its savepoint only. A parent stopped meanwhile takes no new
/// follow-up (`None`): the files of the transaction are still registered. Call [`woken`] after the commit.
pub async fn enqueue_in(
    tx: &mut sqlx::PgConnection,
    new: &NewTask,
) -> Result<Option<tasks::Enqueued>, TaskError> {
    for _ in 0..3 {
        let mut sp = sqlx::Connection::begin(&mut *tx).await?;
        match tasks::store::insert_in(&mut sp, new, tasks::Entry::Call).await {
            Ok(out) => {
                sp.commit().await?;
                return Ok(Some(out));
            }
            Err(TaskError::Cancelled) => return Ok(None),
            Err(TaskError::Db(e)) if tasks::store::is_unique_violation(&e) => {}
            Err(e) => return Err(e),
        }
    }
    Err(TaskError::Failed("dedupe key contended".into()))
}

/// The dispatcher and the progress of what a committed transaction enqueued.
pub async fn woken(st: &AppState) {
    st.tasks.wake();
    st.tasks.changed(&st.hub);
    st.ingest.queue.refresh(st, None, None).await;
}

/// Enriched files of the current backlog, for the legacy `task.progress` of `PostImportEnrich`: the backlog
/// is read from the rows (first attempts still to run), so a cancelled, deleted or retry-waiting task never holds it.
#[derive(Default)]
pub struct Queue {
    done: std::sync::atomic::AtomicU64,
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

/// The `Enrich` task of a file, its subject the media's until the body reads the file's own.
async fn enrich_new(
    tx: &mut sqlx::PgConnection,
    media: i32,
    file_id: i32,
    bulk: bool,
) -> sqlx::Result<NewTask> {
    let subject: Option<Value> =
        sqlx::query_as::<_, (String, String)>("SELECT title, type FROM media WHERE id = $1")
            .bind(media)
            .fetch_optional(&mut *tx)
            .await?
            .and_then(|(title, kind)| {
                serde_json::to_value(Subject::media(media, &title, MediaKind::parse(&kind))).ok()
            });
    let mut new = under(
        NewTask::new("Enrich")
            .media(media, Some(file_id))
            .payload(json!({"fileId": file_id, "mediaId": media, "bulk": bulk})),
    );
    if let Some(s) = subject {
        new = new.subject(s);
    }
    if bulk {
        new = new.priority(band::BACKGROUND);
        if tasks::current().is_none() {
            new = new.origin(Origin::system());
        }
    }
    Ok(new)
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
        let queued = async {
            let mut tx = st.db.begin().await?;
            let new = enrich_new(&mut tx, media, file_id, bulk).await?;
            let q = enqueue_in(&mut tx, &new).await?;
            tx.commit().await?;
            Ok::<_, TaskError>(q)
        }
        .await;
        match queued {
            Ok(q) => {
                woken(st).await;
                q.map(|q| q.id)
            }
            Err(e) => {
                tracing::warn!("Post-import enrich of file #{file_id} not queued: {e}");
                None
            }
        }
    }

    /// No first attempt of an enrichment is left to run.
    pub async fn is_idle(&self, st: &AppState) -> bool {
        pending(st, None).await == 0
    }

    /// Emits the backlog; `exclude` is the task whose first attempt just ended.
    pub async fn refresh(&self, st: &AppState, exclude: Option<i64>, subject: Option<Subject>) {
        use std::sync::atomic::Ordering::Relaxed;
        let left = pending(st, exclude).await;
        let done = self.done.load(Relaxed);
        if left == 0 {
            self.done.store(0, Relaxed);
        }
        if left > 0 || done > 0 {
            progress(st, done, done + left, subject);
        }
    }

    /// The first attempt of a task ended, whatever its outcome: a retry waits outside the backlog.
    async fn finished(&self, st: &AppState, task: i64) {
        self.done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.refresh(st, Some(task), None).await;
    }
}

async fn pending(st: &AppState, exclude: Option<i64>) -> u64 {
    sqlx::query_scalar::<_, i64>(
        r#"SELECT count(*) FROM tasks WHERE kind = 'Enrich' AND attempt = 0
           AND state IN ('queued', 'running', 'paused') AND ($1::bigint IS NULL OR id <> $1)"#,
    )
    .bind(exclude)
    .fetch_one(&st.db)
    .await
    .map_or(0, |n| u64::try_from(n).unwrap_or(0))
}

/// An `Enrich` row ended (cancelled with its root, failed for good, done): the backlog moves on.
pub fn enrich_ended(st: AppState, _: tasks::Ended) -> futures_util::future::BoxFuture<'static, ()> {
    Box::pin(async move { st.ingest.queue.refresh(&st, None, None).await })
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
    let first = ctx.row.attempt == 0;
    // The file was deleted while the task waited: nothing is left to enrich.
    let Some(id) = ctx.row.media_file_id else {
        st.ingest.queue.finished(st, ctx.row.id).await;
        return Ok(None);
    };
    let bulk = ctx.row.payload["bulk"].as_bool().unwrap_or(false);
    let subject = file_subject(st, id).await;
    let book = subject
        .as_ref()
        .is_some_and(|s| s.media_type.is_some_and(super::registers));
    if let Some(s) = subject.as_ref().and_then(|s| serde_json::to_value(s).ok()) {
        sqlx::query("UPDATE tasks SET subject = $2 WHERE id = $1")
            .bind(ctx.row.id)
            .bind(s)
            .execute(&st.db)
            .await?;
    }
    st.ingest.queue.refresh(st, None, subject.clone()).await;
    let out = enrich(st, id, bulk, ctx.row.id).await;
    if !book && let Some(media) = ctx.row.media_id {
        let mut search = NewTask::new("SubtitleSearchFile")
            .media(media, Some(id))
            .payload(json!({"fileId": id, "mediaId": media}))
            .parent(ctx.row.id);
        if let Some(subject) = subject.as_ref().and_then(|s| serde_json::to_value(s).ok()) {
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
    if first {
        st.ingest.queue.finished(st, ctx.row.id).await;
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
    info.video[0].rotation = p.and_then(|v| v.rotation).or(info.video[0].rotation);
    info.video[0].mirrored = p.and_then(|v| v.mirrored).or(info.video[0].mirrored);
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

/// A crop saved without its rotation may have been measured on the unturned picture.
pub(crate) fn unrotated_crop(v: &VideoStreamInfo) -> bool {
    v.crop.is_some() && v.rotation.is_none()
}

/// Gives `fresh` the crop saved in `old`. False, copying nothing, for a turned file saved without its
/// rotation: that crop was measured on the unturned picture.
fn carry_crop(old: &VideoStreamInfo, fresh: &mut VideoStreamInfo) -> bool {
    if unrotated_crop(old) && fresh.turned() == Some(true) {
        return false;
    }
    fresh.crop = old.crop.clone();
    fresh.crop_stable = old.crop_stable;
    true
}

/// A re-probe without the crop keeps the saved one, or scans again where that one cannot be trusted.
/// A failed scan leaves the saved crop without rotation, so it is scanned again.
pub(crate) async fn keep_crop(st: &AppState, path: &Path, old: &MediaInfo, fresh: &mut MediaInfo) {
    let (Some(old), Some(v)) = (old.video.first(), fresh.video.first_mut()) else {
        return;
    };
    if carry_crop(old, v) {
        return;
    }
    let scanned =
        super::probe(st, path, true)
            .await
            .and_then(|p| match p.info.video.into_iter().next() {
                Some(s) => Ok(s),
                None => Err(p.info.error.unwrap_or_default()),
            });
    match scanned {
        Ok(s) => {
            v.crop = s.crop;
            v.crop_stable = s.crop_stable;
        }
        Err(e) => {
            tracing::warn!("Crop of \"{}\" failed: {e}", path.display());
            v.rotation = None;
            v.crop = old.crop.clone();
            v.crop_stable = old.crop_stable;
        }
    }
}

/// Writes only `video[0].crop` and `cropStable` (absent when unknown, as serialised): the rest may have
/// moved. `rotation` and `mirrored` go with them, or the engine would ignore a turned file's new crop.
pub(super) async fn store_crop(
    db: &sqlx::PgPool,
    id: i32,
    probed: Option<&VideoStreamInfo>,
) -> sqlx::Result<()> {
    let crop = serde_json::json!(probed.and_then(|v| v.crop.as_ref()));
    let stable = serde_json::json!(probed.and_then(|v| v.crop_stable));
    let rotation = serde_json::json!(probed.and_then(|v| v.rotation));
    let mirrored = serde_json::json!(probed.and_then(|v| v.mirrored));
    sqlx::query!(
        r#"UPDATE media_files SET "streamInfo" = jsonb_set("streamInfo", '{video,0}',
             ("streamInfo"->'video'->0) - 'crop' - 'cropStable'
               || jsonb_strip_nulls(jsonb_build_object(
                    'crop', $2::jsonb, 'cropStable', $3::jsonb, 'rotation', $4::jsonb,
                    'mirrored', $5::jsonb)))
           WHERE id = $1 AND jsonb_array_length("streamInfo"->'video') > 0"#,
        id,
        crop,
        stable,
        rotation,
        mirrored
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Per-media settle, re-armed by each import of the media (rule 37): a task whose `notBefore` moves later.
#[derive(Default)]
pub struct Settle(std::sync::Mutex<std::collections::HashSet<i32>>);

/// A media whose settle waits for the end of a batch: its imports queue none until the hold is dropped.
pub struct Hold<'a>(&'a Settle, i32);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        self.0.0.lock_clean().remove(&self.1);
    }
}

impl Settle {
    /// Holds the media's settle, for a batch that registers its files one by one.
    pub fn hold(&self, media_id: i32) -> Hold<'_> {
        self.0.lock_clean().insert(media_id);
        Hold(self, media_id)
    }

    /// Queues the media's settle after its enrichments; a settle already queued moves under the current task.
    pub async fn schedule(&self, st: &AppState, media_id: i32) {
        if self.0.lock_clean().contains(&media_id) {
            return;
        }
        let queued = async {
            let mut tx = st.db.begin().await?;
            settle_in(&mut tx, media_id).await?;
            tx.commit().await?;
            Ok::<_, TaskError>(())
        }
        .await;
        match queued {
            Ok(()) => {
                st.tasks.wake();
                st.tasks.changed(&st.hub);
            }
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

/// The settle in the caller's transaction, `after` the enrichments of the media it can see (its own included).
async fn settle_in(tx: &mut sqlx::PgConnection, media_id: i32) -> Result<(), TaskError> {
    let media_type: Option<String> = sqlx::query_scalar("SELECT type FROM media WHERE id = $1")
        .bind(media_id)
        .fetch_optional(&mut *tx)
        .await?;
    let enriching: Vec<i64> = sqlx::query_scalar(
        r#"SELECT id FROM tasks WHERE kind = 'Enrich' AND "mediaId" = $1
           AND state IN ('queued', 'running', 'paused')"#,
    )
    .bind(media_id)
    .fetch_all(&mut *tx)
    .await?;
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
    let Some(q) = enqueue_in(tx, &new).await? else {
        return Ok(());
    };
    if q.joined
        && let Some(p) = parent
    {
        reparent(tx, q.id, p).await?;
    }
    Ok(())
}

/// Moves a queued task, with its descendants, under `parent` (D3: a re-armed settle follows the later import).
async fn reparent(c: &mut sqlx::PgConnection, id: i64, parent: i64) -> sqlx::Result<()> {
    let root: i64 = sqlx::query_scalar(r#"SELECT "rootId" FROM tasks WHERE id = $1"#)
        .bind(parent)
        .fetch_one(&mut *c)
        .await?;
    let moved = sqlx::query(
        r#"UPDATE tasks SET "parentId" = $2 WHERE id = $1 AND state = 'queued'
           AND "parentId" IS DISTINCT FROM $2 AND id <> $2"#,
    )
    .bind(id)
    .bind(parent)
    .execute(&mut *c)
    .await?;
    if moved.rows_affected() > 0 {
        sqlx::query(
            r#"WITH RECURSIVE d AS (SELECT id FROM tasks WHERE id = $1
                 UNION ALL SELECT t.id FROM tasks t JOIN d ON t."parentId" = d.id)
               UPDATE tasks SET "rootId" = $2 WHERE id IN (SELECT id FROM d)"#,
        )
        .bind(id)
        .bind(root)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

/// The `Settle` body: today's settle, its jobs enqueued as children.
pub async fn settle_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    // The media was deleted while the task waited: nothing is left to settle.
    let Some(media_id) = ctx.row.media_id else {
        return Ok(None);
    };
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
        Some(MediaKind::Album) => return super::music::settled(st, media_id).await,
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

/// Queues the image downloads of a media just imported from a provider; the payload carries what they need.
pub async fn queue_images(
    st: &AppState,
    media: i32,
    provider: Namespace,
    details: &Details,
    seasons: &[SeasonArt],
) {
    let new = under(NewTask::new("MediaImages").media(media, None).payload(json!({
        "mediaId": media, "provider": provider.as_str(), "details": details.images_record(), "seasons": seasons,
    })))
    .origin(Origin::system());
    if let Err(e) = tasks::enqueue(st, new).await {
        tracing::warn!("Images of media #{media} not queued: {e}");
    }
}

/// Queues the cast and crew persistence of a media just imported from a provider.
pub async fn queue_credits(
    st: &AppState,
    media: i32,
    kind: MediaKind,
    provider: Namespace,
    details: &Details,
) {
    let new = under(NewTask::new("MediaCredits").media(media, None).payload(json!({
        "mediaId": media, "provider": provider.as_str(), "kind": kind, "details": details.credits_record(),
    })))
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
    let p = &ctx.row.payload;
    let details = Details::from_value(&p["details"]);
    let seasons: Vec<SeasonArt> = serde_json::from_value(p["seasons"].clone()).unwrap_or_default();
    refresh::download_media_images(&ctx.st, id, &details, &[]).await;
    for (sid, stills, poster) in seasons {
        refresh::download_season_images(&ctx.st, sid, stills, poster).await;
    }
    let st = ctx.st.clone();
    tokio::spawn(async move {
        crate::media::write::artwork::auto::fill(
            &st,
            id,
            crate::media::write::artwork::auto::When::Refresh,
        )
        .await;
    });
    Ok(None)
}

pub async fn credits_task(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let id = media_of(&ctx)?;
    let p = &ctx.row.payload;
    let bad = || TaskError::Failed("credits task without its provider details".into());
    let kind = serde_json::from_value(p["kind"].clone()).map_err(|_| bad())?;
    let provider = p["provider"]
        .as_str()
        .and_then(|n| ctx.st.namespaces().parse(n))
        .ok_or_else(bad)?;
    let details = Details::from_value(&p["details"]);
    crate::metadata::service::persist_credits(&ctx.st, id, kind, provider, &details, &[])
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

/// The follow-ups of files registered in `tx`: one `Enrich` each and the media's `Settle` after them (D1).
/// The caller commits, then calls [`woken`].
pub async fn follow_up_in(
    tx: &mut sqlx::PgConnection,
    media_id: i32,
    files: &[i32],
    bulk: bool,
) -> Result<(), TaskError> {
    for &f in files {
        let new = enrich_new(tx, media_id, f, bulk).await?;
        enqueue_in(tx, &new).await?;
    }
    settle_in(tx, media_id).await
}

/// What an import leaves to do once its files are registered: sync the carried subtitles.
pub async fn follow_up(st: &AppState, carried: Vec<i32>) {
    for id in carried {
        let sync = under(NewTask::new("SubtitleAutoSync").payload(json!({"subtitleId": id})));
        if let Err(e) = tasks::enqueue(st, sync).await {
            tracing::warn!("Auto-sync of carried subtitle #{id} not queued: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crop_scanned_on_the_unturned_picture_is_not_carried() {
        let video = |rotation, height: Option<u32>| VideoStreamInfo {
            rotation,
            crop: height.map(|height| fliks_engine_core::api::CropInfo {
                width: 1920,
                height,
                x: 0,
                y: 0,
            }),
            crop_stable: height.map(|_| true),
            ..Default::default()
        };
        for (saved, fresh, carried) in [
            (video(None, Some(800)), Some(90), false),
            (video(None, Some(800)), Some(180), false),
            (video(None, Some(800)), Some(0), true),
            (video(Some(90), Some(800)), Some(90), true),
            (video(None, None), Some(90), true),
        ] {
            let mut v = video(fresh, None);
            assert_eq!(carry_crop(&saved, &mut v), carried, "{fresh:?}");
            assert_eq!(v.crop, saved.crop.clone().filter(|_| carried));
        }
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
