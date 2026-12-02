//! A file renamed on disk: its row and its sidecars' rows follow in one transaction.
use sqlx::PgConnection;

/// Re-aims the row of `file_id` at `rel` and each `(from, to)` subtitle path of it. With `from` the
/// update is conditional on the row still having that path, so a replay changes nothing; the result says
/// whether the row moved.
pub async fn rename_rows(
    c: &mut PgConnection,
    file_id: i32,
    from: Option<&str>,
    rel: &str,
    renamed: &[(String, String)],
) -> sqlx::Result<bool> {
    let moved = sqlx::query(
        r#"UPDATE media_files SET "relativePath" = $2 WHERE id = $1 AND ($3::text IS NULL OR "relativePath" = $3)"#,
    )
    .bind(file_id)
    .bind(rel)
    .bind(from)
    .execute(&mut *c)
    .await?
    .rows_affected()
        > 0;
    for (a, b) in renamed.iter().filter(|_| moved) {
        // `hashMatched` stays: the timeline and the original hash are unchanged.
        sqlx::query(
            r#"UPDATE subtitle_files SET "filePath" = $3 WHERE "mediaFileId" = $1 AND "filePath" = $2"#,
        )
        .bind(file_id)
        .bind(a)
        .bind(b)
        .execute(&mut *c)
        .await?;
    }
    Ok(moved)
}
