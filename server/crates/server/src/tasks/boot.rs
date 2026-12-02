//! Boot recovery (D12): what a restart did to the rows that were running.
use super::{
    kinds::{self, Executor, Restart},
    model::TaskRow,
    store::ROOT_STOPPED,
};
use serde_json::{Value, json};
use sqlx::PgPool;

/// A row that resumed twice without making progress.
const CRASH_LOOP: u8 = 2;
const CHILDREN: &str = "children";
const INTERRUPTED: &str = "system.command_interrupted";
const CRASH_LOOP_KEY: &str = "tasks.error.crash_loop";

/// What one running row becomes.
#[derive(Debug, PartialEq, Eq)]
pub enum Fate {
    Requeue { recoveries: i16 },
    Fail(&'static str),
    Keep,
}

/// A row in phase `children` has no body left to restart: it waits for its descendants, whatever its kind's
/// restart rule. Only a resumable root re-runs its body there (it skips the children it enqueued, and is not
/// counted: its body made its progress before the restart).
pub fn fate(row: &TaskRow) -> Fate {
    let Some(kind) = kinds::lookup(&row.kind) else {
        return Fate::Fail(INTERRUPTED);
    };
    match (kind.executor, kind.on_restart) {
        (Executor::Engine | Executor::Worker, _) => Fate::Keep,
        (_, Restart::Fail | Restart::Rollback) if row.phase.as_deref() == Some(CHILDREN) => {
            Fate::Keep
        }
        (_, Restart::Fail | Restart::Rollback) => Fate::Fail(INTERRUPTED),
        (Executor::Server, Restart::Resume)
            if !row.is_root() && row.phase.as_deref() == Some(CHILDREN) =>
        {
            Fate::Keep
        }
        (Executor::Server, Restart::Resume) if !(kind.resumes)(row) => {
            if row.phase.as_deref() == Some(CHILDREN) {
                Fate::Keep
            } else {
                Fate::Fail(INTERRUPTED)
            }
        }
        (Executor::Server, Restart::Resume) => {
            let counted = !(row.is_root() && row.phase.as_deref() == Some(CHILDREN));
            let recoveries = row.recoveries + i16::from(counted);
            if recoveries >= i16::from(CRASH_LOOP) {
                Fate::Fail(CRASH_LOOP_KEY)
            } else {
                Fate::Requeue { recoveries }
            }
        }
    }
}

fn error(key: &str) -> Value {
    json!({ "key": key })
}

/// Settles the rows a stopped server left behind; skipped under `FLIKS_DISABLE_CRON=1` so seeded rows stay as recorded.
/// A rolled-back kind fails here; its own rollback runs where its domain recovers. A `committing` worker job is left
/// to `queue::recover`, which finishes or undoes its swap.
pub async fn recover(db: &PgPool) -> sqlx::Result<u64> {
    if crate::jobs::cron_disabled() {
        return Ok(0);
    }
    let mut touched = 0;
    touched += sqlx::query(
        r#"UPDATE tasks SET state = 'cancelled', "endedAt" = now(), phase = NULL
           WHERE state = 'running' AND "stoppedBy" IS NOT NULL AND phase IS DISTINCT FROM 'committing'"#,
    )
    .execute(db)
    .await?
    .rows_affected();
    touched += sqlx::query(
        r#"UPDATE tasks SET state = 'failed', "endedAt" = now(), error = $2
           WHERE kind <> ALL($1) AND state IN ('queued', 'running', 'paused')"#,
    )
    .bind(kinds::names())
    .bind(error(INTERRUPTED))
    .execute(db)
    .await?
    .rows_affected();
    let running: Vec<TaskRow> = sqlx::query_as("SELECT * FROM tasks WHERE state = 'running'")
        .fetch_all(db)
        .await?;
    for row in &running {
        match fate(row) {
            Fate::Keep => {}
            Fate::Requeue { recoveries } => {
                sqlx::query(
                    r#"UPDATE tasks SET state = 'queued', "startedAt" = NULL, phase = NULL, recoveries = $2
                       WHERE id = $1"#,
                )
                .bind(row.id)
                .bind(recoveries)
                .execute(db)
                .await?;
            }
            Fate::Fail(key) => {
                sqlx::query(
                    r#"UPDATE tasks SET state = 'failed', "endedAt" = now(), phase = NULL, error = $2
                       WHERE id = $1"#,
                )
                .bind(row.id)
                .bind(error(key))
                .execute(db)
                .await?;
            }
        }
        touched += 1;
    }
    touched += orphans(db).await?;
    if touched > 0 {
        tracing::warn!("Settled {touched} unfinished task(s) on startup");
    }
    Ok(touched)
}

const INTERRUPTED_BY_RESTORE: &str = "tasks.error.interrupted_by_restore";

/// The restored database (D11): the backup that made the dump ended, the other running server and engine work was
/// cut by the replay, rows of an unknown kind fail as at boot, queued and paused rows stay (a root waiting for its
/// children keeps them), and the global pause is cleared.
pub async fn after_restore(db: &PgPool) -> sqlx::Result<()> {
    sqlx::query(
        r#"UPDATE tasks SET state = 'done', "endedAt" = now(), phase = NULL
           WHERE kind = 'Backup' AND state = 'running' AND "parentId" IS NULL"#,
    )
    .execute(db)
    .await?;
    let owned: Vec<&str> = kinds::all()
        .iter()
        .filter(|k| matches!(k.executor, Executor::Server | Executor::Engine))
        .map(|k| k.name)
        .collect();
    sqlx::query(
        r#"UPDATE tasks SET state = 'failed', "endedAt" = now(), phase = NULL, error = $2
           WHERE state = 'running' AND kind = ANY($1) AND phase IS DISTINCT FROM 'children'"#,
    )
    .bind(&owned)
    .bind(error(INTERRUPTED_BY_RESTORE))
    .execute(db)
    .await?;
    sqlx::query(
        r#"UPDATE tasks SET state = 'failed', "endedAt" = now(), error = $2
           WHERE state IN ('queued', 'running', 'paused') AND kind <> ALL($1)"#,
    )
    .bind(kinds::names())
    .bind(error(INTERRUPTED))
    .execute(db)
    .await?;
    orphans(db).await?;
    sqlx::query(
        r#"UPDATE task_control SET "pausedSince" = NULL, "pausedUntil" = NULL WHERE id = 1"#,
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Active descendants of an ended task cannot run: they are cancelled, level by level.
async fn orphans(db: &PgPool) -> sqlx::Result<u64> {
    let mut total = 0;
    for _ in 0..10 {
        let n = sqlx::query(
            r#"UPDATE tasks SET state = 'cancelled', "endedAt" = now(), error = $1
               WHERE state IN ('queued', 'paused') AND "parentId" IN
                 (SELECT id FROM tasks WHERE state IN ('failed', 'cancelled'))"#,
        )
        .bind(error(ROOT_STOPPED))
        .execute(db)
        .await?
        .rows_affected();
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::model::{OriginKind, TaskState};
    use chrono::Utc;

    fn row(kind: &str, parent: Option<i64>, phase: Option<&str>, recoveries: i16) -> TaskRow {
        TaskRow {
            id: 1,
            parent_id: parent,
            root_id: 1,
            kind: kind.into(),
            lane: kind.into(),
            dedupe_key: None,
            payload: json!({}),
            media_id: None,
            media_file_id: None,
            subject: None,
            label: None,
            state: TaskState::Running,
            phase: phase.map(Into::into),
            priority: 0,
            position: 1,
            not_before: Utc::now(),
            attempt: 0,
            rerun_requested: false,
            exempt: false,
            recoveries,
            retried_by: None,
            engine_job_id: None,
            origin_kind: OriginKind::System,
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
    fn a_resumable_kind_requeues_and_counts_the_recovery() {
        let r = row("RefreshPluginSources", None, Some("body"), 0);
        assert_eq!(fate(&r), Fate::Requeue { recoveries: 1 });
    }

    #[test]
    fn a_root_in_its_children_phase_is_not_counted() {
        let r = row("RefreshPluginSources", None, Some("children"), 1);
        assert_eq!(fate(&r), Fate::Requeue { recoveries: 1 });
    }

    #[test]
    fn a_child_in_its_children_phase_is_kept_not_requeued() {
        let r = row("RefreshPluginSources", Some(7), Some("children"), 0);
        assert_eq!(fate(&r), Fate::Keep);
    }

    #[test]
    fn the_second_recovery_is_a_crash_loop() {
        let r = row("RefreshPluginSources", None, Some("body"), 1);
        assert_eq!(fate(&r), Fate::Fail(CRASH_LOOP_KEY));
    }

    #[test]
    fn a_fail_kind_and_an_unknown_kind_fail_interrupted() {
        assert_eq!(fate(&row("Backup", None, None, 0)), Fate::Fail(INTERRUPTED));
        assert_eq!(fate(&row("Gone", None, None, 0)), Fate::Fail(INTERRUPTED));
    }

    #[test]
    fn an_in_place_library_import_resumes_and_a_transfer_or_plugin_call_fails() {
        let mut r = row("LibraryTitle", Some(7), Some("body"), 0);
        r.payload = json!({"source": "library", "item": {"transfer": null}});
        assert_eq!(fate(&r), Fate::Requeue { recoveries: 1 });
        // A body that ended only waits for its follow-ups: it is kept, never run again.
        let children = TaskRow {
            phase: Some("children".into()),
            ..r.clone()
        };
        assert_eq!(fate(&children), Fate::Keep);
        // A library import with no item, a payload the body never wrote, is not resumed.
        let no_item = TaskRow {
            payload: json!({"source": "library"}),
            ..r.clone()
        };
        assert_eq!(fate(&no_item), Fate::Fail(INTERRUPTED));
        r.payload = json!({"source": "library", "item": {"transfer": "copy"}});
        assert_eq!(fate(&r), Fate::Fail(INTERRUPTED));
        r.payload = json!({"source": "library", "item": {"reorganize": true}});
        assert_eq!(fate(&r), Fate::Fail(INTERRUPTED));
        r.kind = "Import".into();
        r.payload = json!({"source": "plugin"});
        assert_eq!(fate(&r), Fate::Fail(INTERRUPTED));
    }
}
