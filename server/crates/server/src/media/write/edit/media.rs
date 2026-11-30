//! `PATCH /api/media/:id/metadata`: the fields of `Field` the media's kind carries.
use super::{MAX_OVERVIEW, MAX_SHORT, MAX_TITLE, bad, day, names, parse, set_credits, text};
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson},
    },
    libraries::visibility,
    media::{details::set_release_dates, field_sources, items::lock_versions, service::body::Body},
    state::AppState,
};
use axum::{Json, extract::State};
use fliks_domain::{
    acl::Action,
    media::{kind::MediaKind, release::ReleaseKind},
    metadata::field::Field,
};
use serde_json::{Value, json};
use sqlx::PgConnection;

const STATUSES: [&str; 6] = [
    "tba",
    "announced",
    "released",
    "ended",
    "continuing",
    "deleted",
];

/// The fields `set` writes for a kind.
fn editable(kind: MediaKind) -> &'static [Field] {
    use Field::*;
    match kind {
        MediaKind::Movie => &[
            Title,
            OriginalTitle,
            Overview,
            Year,
            Rating,
            Genres,
            Runtime,
            AlternativeTitles,
            ReleaseDates,
            Collection,
            Credits,
            Certifications,
        ],
        MediaKind::Series => &[
            Title,
            OriginalTitle,
            Overview,
            Year,
            Rating,
            Genres,
            Runtime,
            Status,
            AlternativeTitles,
            Credits,
            Certifications,
        ],
        MediaKind::Album | MediaKind::Podcast => &[Title, Overview, Year, Genres],
        MediaKind::Book => &[Title, Subtitle, Overview, Year, Rating, Genres, Authors],
        MediaKind::Comic => &[Title, Overview, Year, Publisher, Details],
    }
}

/// The image fields: only `unlock` takes them, a picked image is locked by the image routes.
fn images(kind: MediaKind) -> &'static [Field] {
    match kind {
        MediaKind::Movie | MediaKind::Series => {
            &[Field::PosterUrl, Field::FanartUrl, Field::LogoUrl]
        }
        _ => &[Field::PosterUrl],
    }
}

async fn set_comic_details(c: &mut PgConnection, media: i32) -> sqlx::Result<()> {
    sqlx::query(
        r#"INSERT INTO comic_details ("mediaId") VALUES ($1) ON CONFLICT ("mediaId") DO NOTHING"#,
    )
    .bind(media)
    .execute(c)
    .await
    .map(drop)
}

async fn credits(c: &mut PgConnection, media: i32, b: &Body) -> Result<(), AppError> {
    let Some(Value::Array(list)) = b.0.get("credits") else {
        return Err(bad("set.credits must be an array".to_owned()));
    };
    if list.len() > 2000 {
        return Err(bad("set.credits must have at most 2000 values".to_owned()));
    }
    type Row<'a> = (i32, &'a str, Option<String>, Option<String>, Option<String>);
    let mut rows: Vec<Row> = vec![];
    for (i, v) in list.iter().enumerate() {
        let p = format!("set.credits.{i}.");
        let e = Body::nested(
            v.clone(),
            &["personId", "role", "character", "job", "department"],
            &p,
        )?;
        let person = e.required(e.id("personId")?, "personId", "must be an integer number")?;
        let role = e.required(
            e.one_of("role", &["cast", "crew"])?,
            "role",
            "must be one of the following values: cast, crew",
        )?;
        let (ch, job, dep) = (
            text(&e, "character", true, MAX_SHORT)?.flatten(),
            text(&e, "job", true, MAX_SHORT)?.flatten(),
            text(&e, "department", true, MAX_SHORT)?.flatten(),
        );
        if role == "crew" && (job.is_none() || dep.is_none()) {
            return Err(bad(format!("{p}job and department should not be empty")));
        }
        let role = if role == "cast" { "cast" } else { "crew" };
        rows.push((person, role, ch, job, dep));
    }
    let ids: Vec<i32> = rows.iter().map(|r| r.0).collect();
    let known: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM persons WHERE id = ANY($1)"#)
        .bind(&ids)
        .fetch_one(&mut *c)
        .await?;
    let mut distinct = ids.clone();
    distinct.sort_unstable();
    distinct.dedup();
    if known != distinct.len() as i64 {
        return Err(bad(
            "set.credits names a person that does not exist".to_owned()
        ));
    }
    crate::media::service::orphans::hold(c).await?;
    sqlx::query(
        r#"DELETE FROM media_credits WHERE "mediaId" = $1 AND "editionId" IS NULL AND role IN ('cast', 'crew')"#,
    )
    .bind(media)
    .execute(&mut *c)
    .await?;
    let (mut cast, mut crew) = (0, 0);
    for (person, role, ch, job, dep) in rows {
        let at = if role == "cast" { &mut cast } else { &mut crew };
        sqlx::query(
            r#"INSERT INTO media_credits ("mediaId", "personId", role, position, character, job, department)
               VALUES ($1, $2, $3, $4, $5, $6, $7)"#,
        )
        .bind(media)
        .bind(person)
        .bind(role)
        .bind(*at)
        .bind(if role == "cast" {
            Some(ch.unwrap_or_default())
        } else {
            None
        })
        .bind(job)
        .bind(dep)
        .execute(&mut *c)
        .await?;
        *at += 1;
    }
    Ok(())
}

/// Release dates: the keys the body names; `null` deletes that date.
async fn release_dates(c: &mut PgConnection, media: i32, b: &Body) -> Result<(), AppError> {
    let Some(v @ Value::Object(_)) = b.0.get("releaseDates") else {
        return Err(bad("set.releaseDates must be an object".to_owned()));
    };
    let keys = ReleaseKind::ALL.map(ReleaseKind::wire_key);
    let e = Body::nested(v.clone(), &keys, "set.releaseDates.")?;
    let mut dates = vec![];
    for kind in ReleaseKind::ALL {
        if let Some(d) = day(&e, kind.wire_key())? {
            dates.push((kind, d));
        }
    }
    set_release_dates(c, media, &dates, false).await?;
    Ok(())
}

/// The write of one field of `set`; the caller locks it.
async fn write(
    c: &mut PgConnection,
    id: i32,
    kind: MediaKind,
    field: Field,
    b: &Body,
) -> Result<(), AppError> {
    let k = field.as_str();
    match field {
        Field::Title => {
            let v = text(b, k, false, MAX_TITLE)?.flatten();
            sqlx::query(r#"UPDATE media SET title = $2 WHERE id = $1"#)
                .bind(id)
                .bind(v)
                .execute(c)
                .await?;
        }
        Field::OriginalTitle => {
            let v = text(b, k, true, MAX_TITLE)?.flatten();
            sqlx::query(r#"UPDATE media SET "originalTitle" = $2 WHERE id = $1"#)
                .bind(id)
                .bind(v)
                .execute(c)
                .await?;
        }
        Field::Overview => {
            let v = text(b, k, true, MAX_OVERVIEW)?.flatten();
            sqlx::query(r#"UPDATE media SET overview = $2 WHERE id = $1"#)
                .bind(id)
                .bind(v)
                .execute(c)
                .await?;
        }
        Field::Year => {
            let v = b.int(k)?.flatten();
            if v.is_some_and(|y| !(1..=9999).contains(&y)) {
                return Err(bad("set.year must be between 1 and 9999".to_owned()));
            }
            sqlx::query(r#"UPDATE media SET year = $2 WHERE id = $1"#)
                .bind(id)
                .bind(v)
                .execute(&mut *c)
                .await?;
            if kind == MediaKind::Comic {
                set_comic_details(c, id).await?;
                sqlx::query(r#"UPDATE comic_details SET "startYear" = $2 WHERE "mediaId" = $1"#)
                    .bind(id)
                    .bind(v)
                    .execute(c)
                    .await?;
            }
        }
        Field::Rating => {
            let v = b.num(k)?.flatten();
            if v.is_some_and(|r| !(0.0..=10.0).contains(&r)) {
                return Err(bad("set.rating must be between 0 and 10".to_owned()));
            }
            sqlx::query(r#"UPDATE media SET rating = $2 WHERE id = $1"#)
                .bind(id)
                .bind(v)
                .execute(c)
                .await?;
        }
        Field::Certifications => {
            let v = text(b, k, true, fliks_domain::rating::MAX_LEN)?.flatten();
            let age = v
                .as_deref()
                .and_then(|v| fliks_domain::rating::age("US", v));
            sqlx::query(r#"UPDATE media SET "contentRating" = $2, "ageRating" = $3 WHERE id = $1"#)
                .bind(id)
                .bind(v)
                .bind(age)
                .execute(c)
                .await?;
        }
        Field::Genres | Field::AlternativeTitles => {
            let v = names(b, k, MAX_SHORT)?.unwrap_or_default();
            let col = if field == Field::Genres {
                "genres"
            } else {
                r#""alternativeTitles""#
            };
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE media SET {col} = $2 WHERE id = $1"
            )))
            .bind(id)
            .bind(json!(v))
            .execute(c)
            .await?;
        }
        Field::Runtime => {
            let v = b.int(k)?.flatten();
            if v.is_some_and(|r| !(0..=100_000).contains(&r)) {
                return Err(bad("set.runtime must be between 0 and 100000".to_owned()));
            }
            sqlx::query(r#"UPDATE media SET runtime = $2 WHERE id = $1"#)
                .bind(id)
                .bind(v)
                .execute(c)
                .await?;
        }
        Field::Status => {
            let v = b.required(
                b.one_of(k, &STATUSES)?,
                k,
                &format!(
                    "must be one of the following values: {}",
                    STATUSES.join(", ")
                ),
            )?;
            sqlx::query(r#"UPDATE media SET status = $2::text::media_status_enum WHERE id = $1"#)
                .bind(id)
                .bind(v)
                .execute(c)
                .await?;
        }
        Field::ReleaseDates => release_dates(c, id, b).await?,
        Field::Collection => {
            if !b.0[k].is_null() {
                return Err(bad(
                    "set.collection must be null: a collection is linked by identify".to_owned(),
                ));
            }
            crate::collections::write::hand(c, id, None).await?;
        }
        Field::Credits => credits(c, id, b).await?,
        Field::Subtitle => {
            let v = text(b, k, true, MAX_TITLE)?.flatten();
            sqlx::query(
                r#"INSERT INTO book_details ("mediaId") VALUES ($1) ON CONFLICT ("mediaId") DO NOTHING"#,
            )
            .bind(id)
            .execute(&mut *c)
            .await?;
            sqlx::query(r#"UPDATE book_details SET subtitle = $2 WHERE "mediaId" = $1"#)
                .bind(id)
                .bind(v)
                .execute(c)
                .await?;
        }
        Field::Authors => {
            let list = names(b, k, MAX_SHORT)?.unwrap_or_default();
            set_credits(c, id, None, "author", &list).await?;
        }
        Field::Publisher => {
            let v = text(b, k, true, MAX_SHORT)?.flatten();
            set_comic_details(&mut *c, id).await?;
            sqlx::query(r#"UPDATE comic_details SET publisher = $2 WHERE "mediaId" = $1"#)
                .bind(id)
                .bind(v)
                .execute(c)
                .await?;
        }
        Field::Details => {
            let v = b.0[k].clone();
            let e = Body::nested(v, &["volume"], "set.details.")?;
            let n = e.int("volume")?.flatten();
            if n.is_some_and(|n| n < 0) {
                return Err(bad("set.details.volume must not be less than 0".to_owned()));
            }
            set_comic_details(&mut *c, id).await?;
            sqlx::query(r#"UPDATE comic_details SET volume = $2 WHERE "mediaId" = $1"#)
                .bind(id)
                .bind(n)
                .execute(c)
                .await?;
        }
        _ => unreachable!("{k} is not editable"),
    }
    Ok(())
}

/// `PATCH /api/media/:id/metadata`: each field of `set` is written and locked, each of `unlock` loses its lock.
#[utoipa::path(patch, path = "/api/media/{id}/metadata", responses((status = 200)))]
pub async fn patch_media_metadata(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    ValidJson(v): ValidJson<Value>,
) -> Result<Json<Value>, AppError> {
    let id = super::super::gate(&st, &a, Action::Update, id).await?;
    let kind: String = sqlx::query_scalar(r#"SELECT type FROM media WHERE id = $1"#)
        .bind(id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| crate::libraries::media_not_found(id))?;
    let kind = MediaKind::parse(&kind).ok_or_else(|| crate::libraries::media_not_found(id))?;
    let set_keys: Vec<&str> = editable(kind).iter().map(|f| f.as_str()).collect();
    let lock_keys: Vec<&str> = set_keys
        .iter()
        .copied()
        .chain(images(kind).iter().map(|f| f.as_str()))
        .collect();
    let e = parse(v, &set_keys, &lock_keys)?;
    let mut tx = st.db.begin().await?;
    lock_versions(&mut tx, id).await?;
    sqlx::query_scalar::<_, i32>(r#"SELECT id FROM media WHERE id = $1 FOR UPDATE"#)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| crate::libraries::media_not_found(id))?;
    for key in e.set.0.keys() {
        let field = Field::parse(key).expect("parse admits Field names only");
        write(&mut tx, id, kind, field, &e.set).await?;
        field_sources::lock(&mut *tx, id, field).await?;
    }
    if !e.set.0.is_empty() {
        // Credits, authors and detail fields live outside the row, so the media trigger never fires.
        sqlx::query(r#"UPDATE media SET "updatedAt" = now() WHERE id = $1"#)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let free: Vec<Field> = e.unlock.iter().filter_map(|n| Field::parse(n)).collect();
    field_sources::unlock(&mut *tx, id, &free).await?;
    tx.commit().await?;
    let vis = visibility(&st.db, &a).await?;
    Ok(Json(crate::media::full_detail(&st, &a, id, &vis).await?))
}
