use fliks_server::tasks::store::{self, Filter, View};
use sqlx::PgPool;

async fn task(db: &PgPool, parent: Option<i64>, state: &str, title: &str) -> i64 {
    sqlx::query_scalar(
        r#"WITH n AS (SELECT nextval('tasks_id_seq') AS id)
           INSERT INTO tasks (id, "parentId", "rootId", kind, lane, state, position, "originKind", subject)
           SELECT id, $1, COALESCE($1, id), 'Backup', 'server', $2, id, 'manual',
                  jsonb_build_object('title', $3::text) FROM n RETURNING id"#,
    )
    .bind(parent)
    .bind(state)
    .bind(title)
    .fetch_one(db)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn list_views_and_filters_through_the_store(db: PgPool) {
    let active = task(&db, None, "queued", "matching root").await;
    let child = task(&db, Some(active), "failed", "matching child").await;
    let ended = task(&db, None, "done", "matching history").await;
    task(&db, None, "queued", "unrelated").await;
    let filter = Filter {
        q: Some("matching".into()),
        ..Filter::default()
    };
    for (view, expected) in [
        (View::Live, vec![active]),
        (View::Flat, vec![child, active]),
        (View::History, vec![ended]),
    ] {
        let (rows, total) = store::list(&db, view, &filter, 10, 0).await.unwrap();
        assert_eq!(total, expected.len() as i64);
        assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), expected);
    }
}

#[sqlx::test(migrations = false)]
async fn children_keep_their_order_and_exclude_done_and_skipped(db: PgPool) {
    let parent = task(&db, None, "running", "root").await;
    let queued = task(&db, Some(parent), "queued", "queued").await;
    let failed = task(&db, Some(parent), "failed", "failed").await;
    task(&db, Some(parent), "done", "done").await;
    task(&db, Some(parent), "skipped", "skipped").await;
    let (rows, total) = store::children(&db, parent, 1, 0).await.unwrap();
    assert_eq!(total, 2);
    assert_eq!(rows[0].id, failed);
    let (rows, total) = store::children(&db, parent, 1, 1).await.unwrap();
    assert_eq!(total, 2);
    assert_eq!(rows[0].id, queued);
}

#[sqlx::test(migrations = false)]
async fn empty_task_pages_keep_the_filtered_total(db: PgPool) {
    let active = task(&db, None, "queued", "literal %_ root").await;
    task(&db, Some(active), "failed", "literal %_ child").await;
    task(&db, None, "done", "literal %_ history").await;
    task(&db, None, "queued", "literal other root").await;
    let filter = Filter {
        kinds: Some(vec!["Backup".into()]),
        origin: Some("manual".into()),
        q: Some("%_".into()),
        ..Filter::default()
    };
    for (view, total) in [(View::Live, 1), (View::Flat, 2), (View::History, 1)] {
        for (limit, offset) in [(10, 100), (0, 0)] {
            let (rows, actual) = store::list(&db, view, &filter, limit, offset)
                .await
                .unwrap();
            assert!(rows.is_empty());
            assert_eq!(actual, total);
        }
        let absent = Filter {
            state: Some("paused".into()),
            ..filter.clone()
        };
        for offset in [0, 100] {
            let (rows, total) = store::list(&db, view, &absent, 10, offset).await.unwrap();
            assert!(rows.is_empty());
            assert_eq!(total, 0);
        }
    }
}

#[sqlx::test(migrations = false)]
async fn empty_child_pages_keep_the_parent_and_state_filtered_total(db: PgPool) {
    let parent = task(&db, None, "running", "root").await;
    task(&db, Some(parent), "queued", "visible").await;
    task(&db, Some(parent), "done", "hidden").await;
    task(&db, Some(parent), "skipped", "hidden").await;
    let kept = task(&db, Some(parent), "skipped", "kept").await;
    sqlx::query(r#"UPDATE tasks SET error = '{"key": "tasks.skipped.nothing"}' WHERE id = $1"#)
        .bind(kept)
        .execute(&db)
        .await
        .unwrap();
    let other = task(&db, None, "running", "other root").await;
    task(&db, Some(other), "failed", "other child").await;
    let (rows, total) = store::children(&db, parent, 10, 0).await.unwrap();
    assert_eq!((rows.len(), total), (2, 2));
    for (limit, offset) in [(10, 100), (0, 0)] {
        let (rows, total) = store::children(&db, parent, limit, offset).await.unwrap();
        assert!(rows.is_empty());
        assert_eq!(total, 2);
    }
    for offset in [0, 100] {
        let (rows, total) = store::children(&db, -1, 10, offset).await.unwrap();
        assert!(rows.is_empty());
        assert_eq!(total, 0);
    }
}
