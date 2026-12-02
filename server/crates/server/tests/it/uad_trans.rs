use sqlx::PgPool;

#[sqlx::test(migrations = false)]
async fn the_domain_migration_fails_running_translations(pool: PgPool) {
    fliks_server::db::migrate(&pool).await.unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO media (id, title, type) VALUES (1, 'a', 'movie');
           INSERT INTO subtitle_files ("mediaId", language, "providerType", status) VALUES
             (1, 'fr', 'translated', 'processing'), (1, 'en', 'translated', 'downloaded')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    crate::before_domain_tasks(&pool).await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(crate::migration_section(
        "domain-tasks",
    )))
    .execute(&pool)
    .await
    .unwrap();
    let got: Vec<(String, String, Option<String>)> = sqlx::query_as(
        r#"SELECT language, status::text, "errorMessage" FROM subtitle_files ORDER BY language"#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        got,
        [
            ("en".into(), "downloaded".into(), None),
            (
                "fr".into(),
                "failed".into(),
                Some("activity.subtitle_error_interrupted".into())
            )
        ]
    );
}
