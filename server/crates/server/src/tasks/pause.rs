//! The global pause (D9): one row in `task_control`, an end timer, the staggered catch-up and the exemption classes.
use super::{
    TaskError,
    kinds::{self, Exemption, Kind},
    model::{Origin, OriginKind},
};
use crate::state::AppState;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use std::time::Duration;

/// Held scheduled roots start this far apart when a pause ends.
const STAGGER_SECS: i32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PauseStatus {
    pub active: bool,
    pub since: Option<DateTime<Utc>>,
    pub until: Option<DateTime<Utc>>,
}

impl PauseStatus {
    /// Whole days a pause has lasted (the needs-attention reminder).
    pub fn days(&self, now: DateTime<Utc>) -> i64 {
        self.since.map_or(0, |s| (now - s).num_days())
    }
}

pub async fn status(db: &PgPool) -> sqlx::Result<PauseStatus> {
    let (since, until): (Option<DateTime<Utc>>, Option<DateTime<Utc>>) =
        sqlx::query_as(r#"SELECT "pausedSince", "pausedUntil" FROM task_control WHERE id = 1"#)
            .fetch_one(db)
            .await?;
    Ok(PauseStatus {
        active: since.is_some(),
        since,
        until,
    })
}

/// What starts under the pause. `parent` is the parent's `(exempt, inherited)` for a child, which copies it.
pub fn exempt_for(kind: &Kind, origin: &Origin, parent: Option<(bool, bool)>) -> bool {
    if kind.exemption == Exemption::Always {
        return true;
    }
    match parent {
        Some((exempt, inherited)) => exempt && inherited,
        None => {
            origin.kind == OriginKind::Playback
                || match kind.exemption {
                    Exemption::WhenManual => origin.kind == OriginKind::Manual,
                    Exemption::WhenDownload => origin.kind == OriginKind::Download,
                    Exemption::Never | Exemption::Always => false,
                }
        }
    }
}

/// The label keys of the exemption classes that still start under the pause (the banner).
pub fn exempt_label_keys() -> Vec<&'static str> {
    let any = |e| kinds::all().iter().any(|k| k.exemption == e);
    let mut keys = vec!["tasks.exempt.playback"];
    for (exemption, key) in [
        (Exemption::WhenManual, "tasks.exempt.manual_unit"),
        (Exemption::Always, "tasks.exempt.backup"),
        (Exemption::WhenDownload, "tasks.exempt.download_import"),
    ] {
        if any(exemption) {
            keys.push(key);
        }
    }
    keys
}

/// Starts or moves the pause; it ends by itself at `until`.
pub async fn set(st: &AppState, until: Option<DateTime<Utc>>) -> Result<PauseStatus, TaskError> {
    sqlx::query(
        r#"UPDATE task_control SET "pausedSince" = COALESCE("pausedSince", now()), "pausedUntil" = $1 WHERE id = 1"#,
    )
    .bind(until)
    .execute(&st.db)
    .await?;
    let status = status(&st.db).await?;
    arm_timer(st, until);
    st.tasks.changed(&st.hub);
    Ok(status)
}

/// Ends the pause by hand; `false` when none was active.
pub async fn clear(st: &AppState) -> Result<bool, TaskError> {
    end(st, None).await
}

/// Ends the pause: the held scheduled roots start 30 s apart in enqueue order.
async fn end(st: &AppState, due: Option<DateTime<Utc>>) -> Result<bool, TaskError> {
    let mut tx = st.db.begin().await?;
    let ended = sqlx::query(
        r#"UPDATE task_control SET "pausedSince" = NULL, "pausedUntil" = NULL
           WHERE id = 1 AND "pausedSince" IS NOT NULL AND ($1::timestamptz IS NULL OR "pausedUntil" = $1)"#,
    )
    .bind(due)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    if ended {
        sqlx::query(
            r#"UPDATE tasks t SET "notBefore" = now() + (s.rn - 1) * make_interval(secs => $1)
               FROM (SELECT id, row_number() OVER (ORDER BY position, id) AS rn FROM tasks
                     WHERE state = 'queued' AND "parentId" IS NULL AND "originKind" = 'scheduled'
                       AND NOT exempt AND "notBefore" <= now()) s
               WHERE t.id = s.id"#,
        )
        .bind(f64::from(STAGGER_SECS))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    if ended {
        if due.is_none() {
            st.tasks.cancel_timer();
        }
        st.tasks.wake();
        st.tasks.changed(&st.hub);
    }
    Ok(ended)
}

fn arm_timer(st: &AppState, until: Option<DateTime<Utc>>) {
    let Some(until) = until else {
        return st.tasks.cancel_timer();
    };
    let wait = (until - Utc::now()).to_std().unwrap_or(Duration::ZERO);
    let st2 = st.clone();
    let handle = tokio::spawn(async move {
        tokio::time::sleep(wait).await;
        if let Err(e) = end(&st2, Some(until)).await {
            tracing::error!("global pause: cannot end it: {e}");
        }
    });
    st.tasks.replace_timer(handle);
}

/// Boot: a pause whose end passed while the server was down ends now; a pending end gets its timer.
pub async fn boot(st: &AppState) -> Result<(), TaskError> {
    let status = status(&st.db).await?;
    if status.active
        && let Some(until) = status.until
    {
        arm_timer(st, Some(until));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::kinds::lookup;

    fn with(exemption: Exemption) -> Kind {
        Kind {
            exemption,
            ..Kind::server("T", "c", "l")
        }
    }

    #[test]
    fn root_exemption_follows_kind_and_origin() {
        let manual = Origin::manual(Some(1));
        let playback = Origin::new(OriginKind::Playback);
        let download = Origin::new(OriginKind::Download);
        assert!(exempt_for(&with(Exemption::WhenManual), &manual, None));
        assert!(!exempt_for(
            &with(Exemption::WhenManual),
            &Origin::scheduled(),
            None
        ));
        assert!(exempt_for(&with(Exemption::Never), &playback, None));
        assert!(exempt_for(&with(Exemption::WhenDownload), &download, None));
        assert!(!exempt_for(&with(Exemption::WhenDownload), &manual, None));
        assert!(!exempt_for(&with(Exemption::Never), &manual, None));
        assert!(exempt_for(
            lookup("Backup").unwrap(),
            &Origin::scheduled(),
            None
        ));
    }

    #[test]
    fn a_child_copies_its_parent_unless_the_kind_does_not_inherit() {
        let k = with(Exemption::Never);
        let o = Origin::system();
        assert!(exempt_for(&k, &o, Some((true, true))));
        assert!(!exempt_for(&k, &o, Some((true, false))));
        assert!(!exempt_for(&k, &o, Some((false, true))));
    }

    #[test]
    fn a_pause_counts_whole_days() {
        let now = Utc::now();
        let s = PauseStatus {
            active: true,
            since: Some(now - chrono::Duration::hours(50)),
            until: None,
        };
        assert_eq!(s.days(now), 2);
    }
}
