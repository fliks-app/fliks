//! Stop, pause, resume, prioritize, retry and interrupt (D7, D8, D9, D10, D13). A refusal carries the reason key of the 409.
use super::{
    TaskError,
    dispatcher::{complete_chain, signal_all},
    exec::worker,
    kinds::{self, Executor, Kind},
    model::{Origin, TaskRow, TaskState, band},
    pause::{self, PauseStatus},
    store::{self, Entry, ROOT_STOPPED},
};
use crate::state::AppState;
use serde_json::json;

#[derive(Debug)]
pub enum ControlError {
    NotFound,
    /// 409, with the translation key of the reason.
    Conflict(&'static str),
    Db(sqlx::Error),
}

impl ControlError {
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::Conflict(r) => Some(r),
            _ => None,
        }
    }
}

impl From<sqlx::Error> for ControlError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

impl From<TaskError> for ControlError {
    fn from(e: TaskError) -> Self {
        match e {
            TaskError::Db(e) => Self::Db(e),
            other => Self::Db(sqlx::Error::Protocol(other.to_string())),
        }
    }
}

type Check = Result<(), &'static str>;

fn check_stop(row: &TaskRow, kind: Option<&Kind>) -> Check {
    if !row.state.is_active() {
        return Err("tasks.stop.not_active");
    }
    match kind {
        Some(_) if row.kind == "Import" && row.payload["source"] == "plugin" => {
            Err("tasks.stop.download_import")
        }
        Some(k) if k.executor == Executor::Worker && row.phase.as_deref() == Some("committing") => {
            Err("tasks.stop.unavailable")
        }
        Some(k) if k.stoppable => Ok(()),
        Some(_) => Err("tasks.stop.unavailable"),
        None => Err("tasks.stop.external"),
    }
}

fn check_pause(row: &TaskRow, kind: Option<&Kind>, queued_below: bool) -> Check {
    if !row.is_root() || !kind.is_some_and(|k| k.pausable) {
        return Err("tasks.error.not_pausable");
    }
    if !matches!(row.state, TaskState::Queued | TaskState::Running) {
        return Err("tasks.pause.state");
    }
    if queued_below {
        Ok(())
    } else {
        Err("tasks.pause.nothing_queued")
    }
}

fn check_resume(row: &TaskRow) -> Check {
    if row.is_root() && row.state == TaskState::Paused {
        Ok(())
    } else {
        Err("tasks.resume.not_paused")
    }
}

fn check_prioritize(row: &TaskRow, queued_ahead: bool) -> Check {
    if row.state == TaskState::Queued && queued_ahead {
        Ok(())
    } else {
        Err("tasks.error.cannot_prioritize")
    }
}

fn check_retry(row: &TaskRow, kind: Option<&Kind>) -> Check {
    let retryable = row.state == TaskState::Failed
        && row.retried_by.is_none()
        && kind.is_some()
        && !(row.kind == "Import" && row.payload["source"] == "plugin");
    if retryable {
        Ok(())
    } else {
        Err("tasks.error.cannot_retry")
    }
}

fn is_worker(kind: Option<&Kind>) -> bool {
    kind.is_some_and(|k| k.executor == Executor::Worker)
}

fn check_interrupt(row: &TaskRow, kind: Option<&Kind>, pause: &PauseStatus) -> Check {
    if row.state != TaskState::Running {
        Err("tasks.interrupt.not_running")
    } else if !kind.is_some_and(|k| k.interruptible)
        || (is_worker(kind) && row.phase.as_deref() != Some("leased"))
    {
        Err("tasks.interrupt.not_interruptible")
    } else if !pause.active {
        Err("tasks.interrupt.no_pause")
    } else if row.exempt {
        Err("tasks.interrupt.exempt")
    } else {
        Ok(())
    }
}

/// What the row offers (`TaskRow.can`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Can {
    pub stop: bool,
    pub stop_reason: Option<&'static str>,
    pub pause: bool,
    pub resume: bool,
    pub prioritize: bool,
    pub retry: bool,
    pub interrupt: bool,
}

pub fn can(
    row: &TaskRow,
    kind: Option<&Kind>,
    pause: &PauseStatus,
    queued_ahead: bool,
    queued_below: bool,
) -> Can {
    let stop = check_stop(row, kind);
    Can {
        stop: stop.is_ok(),
        stop_reason: stop.err().filter(|_| row.state.is_active()),
        pause: check_pause(row, kind, queued_below).is_ok(),
        resume: check_resume(row).is_ok(),
        prioritize: check_prioritize(row, queued_ahead).is_ok(),
        retry: check_retry(row, kind).is_ok(),
        interrupt: check_interrupt(row, kind, pause).is_ok(),
    }
}

/// `can` with the two facts it reads from the table.
pub async fn can_of(st: &AppState, row: &TaskRow) -> sqlx::Result<Can> {
    let ahead = row.state == TaskState::Queued && store::queued_ahead(&st.db, row).await?;
    let below = row.is_root() && store::has_queued_descendants(&st.db, row.id).await?;
    let paused = pause::status(&st.db).await?;
    Ok(can(row, kinds::lookup(&row.kind), &paused, ahead, below))
}

async fn load(st: &AppState, id: i64) -> Result<(TaskRow, Option<&'static Kind>), ControlError> {
    let row = store::get(&st.db, id)
        .await?
        .ok_or(ControlError::NotFound)?;
    let kind = kinds::lookup(&row.kind);
    Ok((row, kind))
}

fn conflict(c: Check) -> Result<(), ControlError> {
    c.map_err(ControlError::Conflict)
}

/// Queued descendants are cancelled at once, running ones are signalled (a leased job is cancelled where its
/// worker reads it); the task ends when they all ended.
pub async fn stop(st: &AppState, id: i64, user: Option<i32>) -> Result<(), ControlError> {
    let (row, kind) = load(st, id).await?;
    conflict(check_stop(&row, kind))?;
    if is_worker(kind) {
        return stop_job(st, id, user).await;
    }
    // The root is marked before its descendants are read: a child inserted meanwhile is refused.
    sqlx::query(
        r#"UPDATE tasks SET "stoppedBy" = $2,
             error = CASE WHEN $2::int IS NULL THEN COALESCE(error, $3) ELSE error END,
             state = CASE WHEN state IN ('queued', 'paused') THEN 'running' ELSE state END,
             phase = CASE WHEN state IN ('queued', 'paused') THEN 'children' ELSE phase END
           WHERE id = $1 AND state IN ('queued', 'running', 'paused')"#,
    )
    .bind(id)
    .bind(user)
    .bind(json!({ "key": ROOT_STOPPED }))
    .execute(&st.db)
    .await?;
    let running = store::cancel_descendants(&st.db, id, user).await?;
    worker::cancel_running(st, &running).await?;
    signal_all(st, running);
    st.tasks.signal(id);
    complete_chain(st, id).await;
    st.tasks.wake();
    st.tasks.changed(&st.hub);
    Ok(())
}

/// A leased job stops through the worker path: its state turns `cancelled`, which its next heartbeat reads.
async fn stop_job(st: &AppState, id: i64, user: Option<i32>) -> Result<(), ControlError> {
    if !worker::cancel_task(st, id).await? {
        return Err(ControlError::Conflict("tasks.stop.unavailable"));
    }
    sqlx::query(r#"UPDATE tasks SET "stoppedBy" = $2 WHERE id = $1"#)
        .bind(id)
        .bind(user)
        .execute(&st.db)
        .await?;
    st.tasks.wake();
    st.tasks.changed(&st.hub);
    Ok(())
}

/// A root with queued descendants stops dispatching them; a running body stops and resumes later.
pub async fn pause(st: &AppState, id: i64) -> Result<(), ControlError> {
    let (row, kind) = load(st, id).await?;
    let below = store::has_queued_descendants(&st.db, id).await?;
    conflict(check_pause(&row, kind, below))?;
    let n = sqlx::query(
        r#"UPDATE tasks SET state = 'paused' WHERE id = $1 AND state IN ('queued', 'running')"#,
    )
    .bind(id)
    .execute(&st.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ControlError::Conflict("tasks.pause.state"));
    }
    st.tasks.signal(id);
    st.tasks.changed(&st.hub);
    Ok(())
}

/// Back to `queued` unless the body ended (`children`): a body continues idempotently, whatever phase a restart left.
pub async fn resume(st: &AppState, id: i64) -> Result<(), ControlError> {
    let (row, _) = load(st, id).await?;
    conflict(check_resume(&row))?;
    sqlx::query(
        r#"UPDATE tasks SET state = CASE WHEN phase = 'children' THEN 'running' ELSE 'queued' END,
             "notBefore" = CASE WHEN phase = 'children' THEN "notBefore" ELSE now() END
           WHERE id = $1 AND state = 'paused'"#,
    )
    .bind(id)
    .execute(&st.db)
    .await?;
    complete_chain(st, id).await;
    st.tasks.wake();
    st.tasks.changed(&st.hub);
    Ok(())
}

/// Band `user`, ahead of everything queued in its lane.
pub async fn prioritize(st: &AppState, id: i64) -> Result<(), ControlError> {
    let (row, _) = load(st, id).await?;
    let ahead = row.state == TaskState::Queued && store::queued_ahead(&st.db, &row).await?;
    conflict(check_prioritize(&row, ahead))?;
    let lowest = store::lowest_position(&st.db, &row.lane)
        .await?
        .unwrap_or(row.position);
    sqlx::query("UPDATE tasks SET priority = $2, position = $3 WHERE id = $1 AND state = 'queued'")
        .bind(id)
        .bind(band::USER)
        .bind(lowest.min(row.position) - 1)
        .execute(&st.db)
        .await?;
    st.tasks.wake();
    st.tasks.changed(&st.hub);
    Ok(())
}

/// D13: a failed child of an active root runs again in place; anything else becomes a new manual root.
/// Returns the id that now carries the work.
pub async fn retry(st: &AppState, id: i64, user: Option<i32>) -> Result<i64, ControlError> {
    let (row, kind) = load(st, id).await?;
    conflict(check_retry(&row, kind))?;
    if is_worker(kind) {
        let made = worker::retry(st, &row, user).await?;
        return made.ok_or(ControlError::Conflict("tasks.error.cannot_retry"));
    }
    if row.parent_id.is_some() {
        let requeued = sqlx::query(
            r#"UPDATE tasks SET state = 'queued', attempt = attempt + 1, error = NULL, result = NULL,
                 "endedAt" = NULL, "startedAt" = NULL, "notBefore" = now(), phase = NULL, recoveries = 0
               WHERE id = $1 AND state = 'failed'
                 AND EXISTS (SELECT 1 FROM tasks r WHERE r.id = tasks."rootId"
                             AND r.state IN ('queued', 'running', 'paused'))"#,
        )
        .bind(id)
        .execute(&st.db)
        .await;
        match requeued {
            Ok(done) if done.rows_affected() > 0 => {
                st.tasks.wake();
                st.tasks.changed(&st.hub);
                return Ok(id);
            }
            Ok(_) => {}
            Err(e)
                if e.as_database_error()
                    .and_then(|d| d.code())
                    .is_some_and(|c| c == "23505") =>
            {
                return Err(ControlError::Conflict("tasks.error.cannot_retry"));
            }
            Err(e) => return Err(e.into()),
        }
    }
    let again = row.again(Origin::retry_of(user, id), None);
    let made = store::insert(&st.db, again, Entry::Call).await?;
    sqlx::query("UPDATE tasks SET \"retriedBy\" = $2 WHERE id = $1")
        .bind(id)
        .bind(made.id)
        .execute(&st.db)
        .await?;
    st.tasks.wake();
    st.tasks.changed(&st.hub);
    Ok(made.id)
}

/// Stops a running task and puts it back in the queue; it restarts at 0.
pub async fn interrupt(st: &AppState, id: i64) -> Result<(), ControlError> {
    let (row, kind) = load(st, id).await?;
    let paused = pause::status(&st.db).await?;
    conflict(check_interrupt(&row, kind, &paused))?;
    let requeued = if is_worker(kind) {
        crate::queue::store::release(&st.db, id).await?
    } else {
        sqlx::query(
            r#"UPDATE tasks SET state = 'queued', "startedAt" = NULL, phase = NULL
               WHERE id = $1 AND state = 'running'"#,
        )
        .bind(id)
        .execute(&st.db)
        .await?
        .rows_affected()
            > 0
    };
    if !requeued {
        return Err(ControlError::Conflict("tasks.interrupt.not_running"));
    }
    st.tasks.progress().clear(id);
    st.tasks.signal(id);
    st.tasks.wake();
    st.tasks.changed(&st.hub);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::{kinds::lookup, model::OriginKind};
    use chrono::Utc;

    fn row(state: TaskState, parent: Option<i64>) -> TaskRow {
        TaskRow {
            id: 1,
            parent_id: parent,
            root_id: 1,
            kind: "Backup".into(),
            lane: "backup".into(),
            dedupe_key: None,
            payload: json!({}),
            media_id: None,
            media_file_id: None,
            subject: None,
            label: None,
            state,
            phase: None,
            priority: 0,
            position: 1,
            not_before: Utc::now(),
            attempt: 0,
            rerun_requested: false,
            exempt: false,
            recoveries: 0,
            retried_by: None,
            engine_job_id: None,
            origin_kind: OriginKind::Manual,
            origin_user_id: None,
            origin_ref: None,
            stopped_by: None,
            error: None,
            result: None,
            created_at: Utc::now(),
            started_at: None,
            ended_at: None,
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn an_unknown_kind_offers_nothing() {
        let kind = lookup("Gone");
        let r = row(TaskState::Running, None);
        let c = can(
            &r,
            kind,
            &PauseStatus {
                active: true,
                since: None,
                until: None,
            },
            false,
            true,
        );
        assert!(!c.stop && !c.pause && !c.retry && !c.interrupt);
        assert_eq!(c.stop_reason, Some("tasks.stop.external"));
    }

    #[test]
    fn interrupt_needs_the_pause_and_a_non_exempt_interruptible_task() {
        let mut k = Kind::server("T", "c", "l");
        k.interruptible = true;
        let on = PauseStatus {
            active: true,
            since: None,
            until: None,
        };
        let mut r = row(TaskState::Running, None);
        assert!(check_interrupt(&r, Some(&k), &on).is_ok());
        assert_eq!(
            check_interrupt(
                &r,
                Some(&k),
                &PauseStatus {
                    active: false,
                    ..on
                }
            ),
            Err("tasks.interrupt.no_pause")
        );
        r.exempt = true;
        assert_eq!(
            check_interrupt(&r, Some(&k), &on),
            Err("tasks.interrupt.exempt")
        );
    }

    #[test]
    fn prioritize_is_offered_behind_another_task_only() {
        let r = row(TaskState::Queued, None);
        assert!(check_prioritize(&r, true).is_ok());
        assert_eq!(
            check_prioritize(&r, false),
            Err("tasks.error.cannot_prioritize")
        );
    }

    #[test]
    fn retry_wants_a_failed_task_not_retried_yet() {
        let k = lookup("Backup");
        let mut r = row(TaskState::Failed, Some(2));
        assert!(check_retry(&r, k).is_ok());
        r.retried_by = Some(9);
        assert_eq!(check_retry(&r, k), Err("tasks.error.cannot_retry"));
    }

    #[test]
    fn a_plugin_import_is_never_offered_a_retry() {
        let mut r = row(TaskState::Failed, None);
        r.kind = "Import".into();
        r.payload = json!({"source": "plugin"});
        assert_eq!(
            check_retry(&r, lookup("Import")),
            Err("tasks.error.cannot_retry")
        );
        r.kind = "LibraryTitle".into();
        assert!(check_retry(&r, lookup("LibraryTitle")).is_ok());
    }
}
