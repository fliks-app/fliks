//! `PATCH /api/editions/:id/metadata`: the facts of a book edition (`book-metadata.md` rule 8).
use super::{MAX_SHORT, bad, names, parse, set_credits, text};
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson},
    },
    libraries::{accessible_library_ids, assert_media_accessible},
    media::{editions, items::lock_versions},
    state::AppState,
};
use axum::{Json, extract::State};
use fliks_domain::{
    acl::{Action, Subject},
    metadata::field::Field,
};
use serde_json::{Value, json};

const FIELDS: [Field; 6] = [
    Field::Language,
    Field::Publisher,
    Field::PageCount,
    Field::Format,
    Field::Narrators,
    Field::Translators,
];

/// `PATCH /api/editions/:id/metadata`: `language`, `publisher`, `pageCount`, `format`, `narrators`, `translators`.
#[utoipa::path(patch, path = "/api/editions/{id}/metadata", responses((status = 200)))]
pub async fn patch_edition_metadata(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    ValidJson(v): ValidJson<Value>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Update, Subject::Media)?;
    let PathParams(id) = id?;
    let (media, ty): (i32, String) = sqlx::query_as(
        r#"SELECT e."mediaId", m.type FROM editions e JOIN media m ON m.id = e."mediaId" WHERE e.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| AppError::not_found(format!("Edition #{id} not found")))?;
    let libs = accessible_library_ids(&st.db, &a).await?;
    assert_media_accessible(&st.db, media, &libs).await?;
    if ty != "book" {
        return Err(bad(format!("Edition #{id} is not a book edition")));
    }
    let keys: Vec<&str> = FIELDS.iter().map(|f| f.as_str()).collect();
    let e = parse(v, &keys, &keys)?;
    let b = &e.set;
    let language = text(b, "language", true, MAX_SHORT)?;
    let publisher = text(b, "publisher", true, MAX_SHORT)?;
    let format = text(b, "format", true, 8)?;
    if format.as_ref().and_then(|f| f.as_deref()).is_some_and(|f| {
        !f.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    }) {
        return Err(bad(
            "set.format must be lowercase letters and digits".to_owned()
        ));
    }
    let pages = b.int("pageCount")?;
    if pages.flatten().is_some_and(|p| !(1..=100_000).contains(&p)) {
        return Err(bad("set.pageCount must be between 1 and 100000".to_owned()));
    }
    let narrators = names(b, "narrators", MAX_SHORT)?;
    let translators = names(b, "translators", MAX_SHORT)?;
    let mut tx = st.db.begin().await?;
    lock_versions(&mut tx, media).await?;
    sqlx::query(
        r#"UPDATE editions SET language = CASE WHEN $2 THEN $3 ELSE language END,
             publisher = CASE WHEN $4 THEN $5 ELSE publisher END,
             format = CASE WHEN $6 THEN $7 ELSE format END,
             "pageCount" = CASE WHEN $8 THEN $9 ELSE "pageCount" END WHERE id = $1"#,
    )
    .bind(id)
    .bind(language.is_some())
    .bind(language.flatten())
    .bind(publisher.is_some())
    .bind(publisher.flatten())
    .bind(format.is_some())
    .bind(format.flatten())
    .bind(pages.is_some())
    .bind(pages.flatten())
    .execute(&mut *tx)
    .await?;
    for (role, list) in [("narrator", &narrators), ("translator", &translators)] {
        if let Some(list) = list {
            set_credits(&mut tx, media, Some(id), role, list).await?;
        }
    }
    for key in b.0.keys() {
        editions::lock(
            &mut *tx,
            id,
            Field::parse(key).expect("parse admits Field names only"),
        )
        .await?;
    }
    let free: Vec<Field> = e.unlock.iter().filter_map(|n| Field::parse(n)).collect();
    editions::unlock(&mut *tx, id, &free).await?;
    tx.commit().await?;
    let mut out: Value = sqlx::query_scalar(
        r#"SELECT jsonb_build_object('id', e.id, 'mediaId', e."mediaId", 'family', e.family, 'format', e.format,
             'language', e.language, 'title', e.title, 'publisher', e.publisher, 'pageCount', e."pageCount",
             'durationSeconds', e."durationSeconds",
             'narrators', COALESCE((SELECT jsonb_agg(jsonb_build_object('id', p.id, 'name', p.name, 'sortName', p."sortName")
                 ORDER BY c.position, c.id) FROM media_credits c JOIN persons p ON p.id = c."personId"
                 WHERE c."editionId" = e.id AND c.role = 'narrator'), '[]'::jsonb),
             'translators', COALESCE((SELECT jsonb_agg(jsonb_build_object('id', p.id, 'name', p.name, 'sortName', p."sortName")
                 ORDER BY c.position, c.id) FROM media_credits c JOIN persons p ON p.id = c."personId"
                 WHERE c."editionId" = e.id AND c.role = 'translator'), '[]'::jsonb))
           FROM editions e WHERE e.id = $1"#,
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    let rows: Vec<(String, Option<String>, bool)> = sqlx::query_as(
        r#"SELECT field, provider, locked FROM edition_field_sources WHERE "editionId" = $1 ORDER BY field"#,
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    out["fieldSources"] = Value::Object(
        rows.into_iter()
            .map(|(f, p, locked)| (f, json!({"provider": p, "locked": locked})))
            .collect(),
    );
    Ok(Json(out))
}
