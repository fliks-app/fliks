//! The sprite and source-scan tasks of one media file, run for the post-import queue and the rescans.
use super::{file::resolve_file, scan};
use crate::{
    http::AppError,
    state::AppState,
    tasks::{self, Enqueued, NewTask, Origin, OriginKind, band},
};
use fliks_engine_core::api::JobPriority;
use serde_json::{Value, json};

/// A task of `kind` for the file, carrying its media and subject; `None` when the file is gone.
pub(super) async fn file_task(
    st: &AppState,
    kind: &str,
    id: i32,
    payload: Value,
) -> Option<NewTask> {
    let subject = crate::events::subject::for_file(&st.db, id)
        .await
        .ok()
        .flatten()?;
    let media = i32::try_from(subject.media_id?).ok()?;
    Some(
        NewTask::new(kind)
            .media(media, Some(id))
            .subject(serde_json::to_value(&subject).ok()?)
            .payload(payload),
    )
}

/// The band of a caller that still passes an engine priority: an import follow-up passes `Low`.
pub(super) fn band_of(priority: JobPriority) -> i32 {
    match priority {
        JobPriority::High => band::USER,
        JobPriority::Normal => band::NORMAL,
        JobPriority::Low => band::PROGRAMME,
    }
}

fn origin_of(band: i32) -> Origin {
    match band {
        band::USER => Origin::manual(None),
        band::PROGRAMME => Origin::new(OriginKind::Library),
        _ => Origin::system(),
    }
}

/// How a sprite task hangs on another one.
pub(crate) enum Link {
    Alone,
    Child(i64),
    After(i64),
}

/// Enqueues the file's sprite task, joining the one already active; `None` when the file has no probed duration.
pub(crate) async fn enqueue_sprite(
    st: &AppState,
    id: i32,
    force: bool,
    band: i32,
    origin: Origin,
    link: Link,
) -> Result<Option<(NewTask, Enqueued)>, AppError> {
    let file = resolve_file(st, None, i64::from(id)).await?;
    let Some(info) = file
        .info
        .filter(|i| i.duration_seconds.is_some_and(|d| d != 0.0))
    else {
        return Ok(None);
    };
    let payload = json!({"fileId": file.id, "path": file.absolute, "info": info, "force": force});
    let Some(new) = file_task(st, "GenerateSprite", file.id, payload).await else {
        return Ok(None);
    };
    let new = new.priority(band).origin(origin);
    let waits = matches!(link, Link::After(_));
    let new = match link {
        Link::Alone => new,
        Link::Child(p) => new.parent(p),
        Link::After(t) => new.after(t),
    };
    let queued = tasks::enqueue(st, new.clone())
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    // Asked for now: the sprite it joined no longer waits for an optimize job no worker may ever take.
    if queued.joined && !waits {
        sqlx::query(r#"DELETE FROM task_deps WHERE "taskId" = $1 AND edge = 'after'"#)
            .bind(queued.id)
            .execute(&st.db)
            .await?;
        st.tasks.wake();
    }
    Ok(Some((new, queued)))
}

/// Enqueues the file's source scan unless its current version was scanned.
pub async fn scan_file(st: &AppState, id: i32, priority: JobPriority) -> Result<(), AppError> {
    let file = resolve_file(st, None, i64::from(id)).await?;
    let band = band_of(priority);
    scan::schedule(
        st,
        file.id,
        &file.absolute,
        file.info,
        band,
        origin_of(band),
    )
    .await;
    Ok(())
}
