//! Where each field of a media came from, and which are locked (`metadata-orchestrator.md` rules 34-37).
use fliks_domain::{external_id::Namespace, metadata::field::Field};
use sqlx::{PgConnection, PgExecutor};

/// The fields locked on `media`.
pub async fn locked_fields(c: impl PgExecutor<'_>, media: i32) -> sqlx::Result<Vec<Field>> {
    let names = sqlx::query_scalar!(
        r#"SELECT field FROM media_field_sources WHERE "mediaId" = $1 AND locked"#,
        media
    )
    .fetch_all(c)
    .await?;
    Ok(names.iter().filter_map(|n| Field::parse(n)).collect())
}

/// Whether a provider may write the poster of `media`: none yet, or a provider wrote it (`ns` itself when
/// given). A poster of another origin (the file's cover, a folder image, a hand edit) is never replaced.
pub async fn provider_may_write_poster(
    c: impl PgExecutor<'_>,
    media: i32,
    ns: Option<Namespace>,
) -> sqlx::Result<bool> {
    let ns = ns.map(|n| n.as_str().to_owned());
    Ok(sqlx::query_scalar(
        r#"SELECT "posterUrl" IS NULL OR EXISTS (SELECT 1 FROM media_field_sources
             WHERE "mediaId" = $1 AND field = 'posterUrl' AND NOT locked
               AND CASE WHEN $2::text IS NULL THEN provider IS NOT NULL AND provider <> 'file'
                        ELSE provider = $2 END)
           FROM media WHERE id = $1"#,
    )
    .bind(media)
    .bind(ns)
    .fetch_optional(c)
    .await?
    .unwrap_or(false))
}

/// Replaces the unlocked rows of the fields `provenance` names; the rows of other fields stay, so a
/// provider that wrote less than the one before does not erase what the latter wrote.
pub async fn merge_field_sources(
    c: &mut PgConnection,
    media: i32,
    provenance: &[(Field, Namespace)],
) -> sqlx::Result<()> {
    let fields: Vec<&str> = provenance.iter().map(|(f, _)| f.as_str()).collect();
    let providers: Vec<&str> = provenance.iter().map(|(_, p)| p.as_str()).collect();
    sqlx::query(
        r#"DELETE FROM media_field_sources WHERE "mediaId" = $1 AND NOT locked AND field = ANY($2)"#,
    )
    .bind(media)
    .bind(&fields)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        r#"INSERT INTO media_field_sources ("mediaId", field, provider)
           SELECT $1, f, p FROM UNNEST($2::text[], $3::text[]) AS t(f, p)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(media)
    .bind(&fields)
    .bind(&providers)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Locks `field` as a manual value: the next merge leaves it alone.
pub async fn lock(c: impl PgExecutor<'_>, media: i32, field: Field) -> sqlx::Result<()> {
    sqlx::query(
        r#"INSERT INTO media_field_sources ("mediaId", field, provider, locked) VALUES ($1, $2, NULL, true)
           ON CONFLICT ("mediaId", field) DO UPDATE SET provider = NULL, locked = true"#,
    )
    .bind(media)
    .bind(field.as_str())
    .execute(c)
    .await?;
    Ok(())
}

/// Drops the lock of `fields`: the row goes, and the next refresh fills the field again.
pub async fn unlock(c: impl PgExecutor<'_>, media: i32, fields: &[Field]) -> sqlx::Result<()> {
    let names: Vec<&str> = fields.iter().map(|f| f.as_str()).collect();
    sqlx::query(
        r#"DELETE FROM media_field_sources WHERE "mediaId" = $1 AND field = ANY($2) AND locked"#,
    )
    .bind(media)
    .bind(&names)
    .execute(c)
    .await?;
    Ok(())
}

/// The rows whose `lockedFields` array locks the fields a refresh must leave alone.
#[derive(Clone, Copy)]
pub enum Owner {
    ItemGroup,
    Item,
    Person,
}

impl Owner {
    const fn table(self) -> &'static str {
        match self {
            Self::ItemGroup => "item_groups",
            Self::Item => "items",
            Self::Person => "persons",
        }
    }
}

/// Adds `add` to the locked names of a row and removes `drop` from them.
pub async fn set_locked(
    c: impl PgExecutor<'_>,
    owner: Owner,
    id: i32,
    add: &[&str],
    drop: &[&str],
) -> sqlx::Result<()> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"UPDATE {} SET "lockedFields" = ARRAY(SELECT DISTINCT f FROM unnest("lockedFields" || $2::text[]) f
             WHERE f <> ALL($3::text[])) WHERE id = $1"#,
        owner.table()
    )))
    .bind(id)
    .bind(add)
    .bind(drop)
    .execute(c)
    .await?;
    Ok(())
}

/// The locked names of a row.
pub async fn locked_names(
    c: impl PgExecutor<'_>,
    owner: Owner,
    id: i32,
) -> sqlx::Result<Vec<String>> {
    let names: Option<Vec<String>> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT "lockedFields" FROM {} WHERE id = $1"#,
        owner.table()
    )))
    .bind(id)
    .fetch_optional(c)
    .await?;
    Ok(names.unwrap_or_default())
}

/// The fields a file merge must leave alone: locked, set by hand or by a provider.
pub async fn not_from_file(c: impl PgExecutor<'_>, media: i32) -> sqlx::Result<Vec<Field>> {
    let names = sqlx::query_scalar::<_, String>(
        r#"SELECT field FROM media_field_sources
           WHERE "mediaId" = $1 AND (locked OR provider IS DISTINCT FROM 'file')"#,
    )
    .bind(media)
    .fetch_all(c)
    .await?;
    Ok(names.iter().filter_map(|n| Field::parse(n)).collect())
}
