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
