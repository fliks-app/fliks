//! `GET /api/media/calendar` (`media-query.md` rules 47-51).
use super::params::Calendar;
use crate::{
    http::{AppError, kinds::Kinds},
    libraries::Visibility,
};
use chrono::{Datelike, Local, NaiveDate};
use fliks_domain::media::{kind::MediaKind, release::ReleaseKind};
use serde_json::{Value, json};
use sqlx::PgPool;

/// Postgres rejected a date the DTO let through: 400, never a database 500.
fn date_error(e: sqlx::Error) -> AppError {
    match &e {
        sqlx::Error::Database(d) if d.code().is_some_and(|c| c.starts_with("22")) => {
            AppError::bad_request(vec![
                "start and end must be dates Postgres can read".to_owned(),
            ])
        }
        _ => e.into(),
    }
}

/// Both bounds sliced to 10 characters, else the current month in the server's local zone.
fn window(p: &Calendar) -> (String, String) {
    if let (Some(s), Some(e)) = (&p.start, &p.end) {
        let cut = |d: &str| d.chars().take(10).collect::<String>();
        return (cut(s), cut(e));
    }
    let now = Local::now().date_naive();
    let first = NaiveDate::from_ymd_opt(now.year(), now.month(), 1).expect("valid");
    let next = if now.month() == 12 {
        NaiveDate::from_ymd_opt(now.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(now.year(), now.month() + 1, 1)
    }
    .expect("valid");
    (
        first.to_string(),
        (next - chrono::Duration::days(1)).to_string(),
    )
}

pub async fn calendar(
    db: &PgPool,
    p: &Calendar,
    vis: &Visibility,
    declared: &Kinds,
    uid: Option<i32>,
) -> Result<Vec<Value>, AppError> {
    if vis.is_empty() || (p.requested_by_me && uid.is_none()) {
        return Ok(vec![]);
    }
    let (start, end) = window(p);
    let added_by = uid.filter(|_| p.requested_by_me);
    let mut out: Vec<Value> = vec![];

    if p.media_type.is_none_or(|t| !t.has_seasons()) {
        let kinds: Vec<&str> = MediaKind::ALL
            .into_iter()
            .filter(|k| {
                !k.has_seasons() && declared.has(*k) && p.media_type.is_none_or(|t| t == *k)
            })
            .map(MediaKind::as_str)
            .collect();
        let rows = sqlx::query!(
            r#"SELECT m.id AS "id!", m.title AS "title!", m.type AS "kind!", image_url(m."posterUrl") AS poster_url,
  image_url(m."fanartUrl") AS fanart_url, m.status::text AS "status!", m.year,
  dates.by_kind AS "dates!: Value",
  EXISTS (SELECT 1 FROM media_files f WHERE f."mediaId" = m.id) AS "has_file!"
FROM media m
LEFT JOIN LATERAL (SELECT jsonb_object_agg(kind, to_char(date, 'YYYY-MM-DD')) AS by_kind
                   FROM media_release_dates WHERE "mediaId" = m.id AND "editionId" IS NULL) dates ON true
WHERE m.type = ANY($6)
  AND EXISTS (SELECT 1 FROM media_release_dates w WHERE w."mediaId" = m.id AND w."editionId" IS NULL
              AND w.date BETWEEN $1::text::date AND $2::text::date)
  AND ($3::bool IS NOT TRUE OR m.monitored = true) AND ($4::int IS NULL OR m."addedById" = $4)
  AND media_visible(m."libraryId", m.type, m."ageRating", $5, $7, $8)
ORDER BY m.id"#,
            start,
            end,
            p.monitored_only,
            added_by,
            &vis.libs,
            &kinds as &[&str],
            vis.max_age,
            vis.unrated
        )
        .fetch_all(db)
        .await
        .map_err(date_error)?;
        for m in rows {
            let kind = crate::db::kind(&m.kind)?;
            let entry = |event: &str, date: &str| {
                json!({"id": m.id, "mediaId": m.id, "title": m.title, "type": kind, "event": event, "date": date,
                    "posterUrl": m.poster_url, "fanartUrl": m.fanart_url, "status": m.status, "year": m.year,
                    "hasFile": m.has_file})
            };
            // the window is compared as raw strings, so a compact `20260301` start selects the media in SQL but emits nothing
            let inside = |k: ReleaseKind| {
                m.dates[k.as_str()]
                    .as_str()
                    .filter(|d| *d >= start.as_str() && *d <= end.as_str())
            };
            let mut specific = false;
            for k in ReleaseKind::ALL.into_iter().filter(|k| !k.is_fallback()) {
                if let Some(d) = inside(k) {
                    specific = true;
                    out.push(entry(k.event(), d));
                }
            }
            for k in ReleaseKind::ALL.into_iter().filter(|k| k.is_fallback()) {
                if let (false, Some(d)) = (specific, inside(k)) {
                    out.push(entry(k.event(), d));
                }
            }
        }
    }

    if declared.has(MediaKind::Series) && p.media_type.is_none_or(MediaKind::has_seasons) {
        let rows = sqlx::query!(
            r#"SELECT ep.id AS "id!", ep."number" AS "episode_number!", ep.title, to_char(ep."airDate", 'YYYY-MM-DD') AS "date!",
  season."number" AS "season_number!", media.id AS "media_id!", media.title AS "media_title!",
  image_url(media."posterUrl") AS poster_url, image_url(media."fanartUrl") AS fanart_url, media.status::text AS "status!", media.year, media.type AS "kind!",
  EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = ep.id) AS "on_disk!"
FROM items ep
INNER JOIN item_groups season ON season.id = ep."groupId"
INNER JOIN media media ON media.id = season."mediaId"
WHERE ep."airDate" BETWEEN $1::text::date AND $2::text::date
  AND ($3::bool IS NOT TRUE OR (media.monitored = true AND season.monitored = true AND ep.monitored = true))
  AND ($4::int IS NULL OR media."addedById" = $4)
  AND media_visible(media."libraryId", media.type, media."ageRating", $5, $6, $7)
ORDER BY ep."airDate" ASC, ep.id ASC"#,
            start,
            end,
            p.monitored_only,
            added_by,
            &vis.libs,
            vis.max_age,
            vis.unrated
        )
        .fetch_all(db)
        .await
        .map_err(date_error)?;
        out.extend(rows.into_iter().map(|e| {
            json!({"id": e.id, "mediaId": e.media_id, "title": e.media_title, "type": e.kind, "event": "airing",
                "date": e.date, "posterUrl": e.poster_url, "fanartUrl": e.fanart_url, "status": e.status,
                "year": e.year, "seasonNumber": e.season_number, "episodeNumber": e.episode_number,
                "episodeTitle": e.title, "hasFile": e.on_disk})
        }));
    }
    if declared.has(MediaKind::Comic) && p.media_type.is_none_or(|t| t == MediaKind::Comic) {
        #[derive(sqlx::FromRow)]
        struct Issue {
            id: i32,
            media_id: i32,
            media_title: String,
            poster_url: Option<String>,
            fanart_url: Option<String>,
            status: String,
            year: Option<i32>,
            label: String,
            title: Option<String>,
            date: String,
            on_disk: bool,
        }
        let rows: Vec<Issue> = sqlx::query_as(
            r#"SELECT i.id, m.id AS media_id, m.title AS media_title, image_url(m."posterUrl") AS poster_url,
  image_url(m."fanartUrl") AS fanart_url, m.status::text AS status, m.year, ci.label, i.title,
  to_char(i."airDate", 'YYYY-MM-DD') AS date,
  EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = i.id) AS on_disk
FROM items i JOIN comic_issues ci ON ci."itemId" = i.id JOIN media m ON m.id = i."mediaId"
WHERE i."airDate" BETWEEN $1::text::date AND $2::text::date
  AND ($3::bool IS NOT TRUE OR (m.monitored = true AND i.monitored = true))
  AND ($4::int IS NULL OR m."addedById" = $4)
  AND media_visible(m."libraryId", m.type, m."ageRating", $5, $6, $7)
ORDER BY i."airDate", i.id"#,
        )
        .bind(&start)
        .bind(&end)
        .bind(p.monitored_only)
        .bind(added_by)
        .bind(&vis.libs)
        .bind(vis.max_age)
        .bind(vis.unrated)
        .fetch_all(db)
        .await
        .map_err(date_error)?;
        out.extend(rows.into_iter().map(|e| {
            json!({"id": e.id, "mediaId": e.media_id, "title": e.media_title, "type": "comic", "event": "release",
                "date": e.date, "posterUrl": e.poster_url, "fanartUrl": e.fanart_url, "status": e.status,
                "year": e.year, "issueNumber": e.label, "issueTitle": e.title, "hasFile": e.on_disk})
        }));
    }
    out.sort_by(|a, b| a["date"].as_str().cmp(&b["date"].as_str()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrations = false)]
    async fn comic_issues_with_a_release_date_are_entries(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'C', '["comic"]');
               INSERT INTO library_folders ("libraryId", path) VALUES (1, '/c');
               INSERT INTO media (id, title, year, type, "libraryId", monitored)
                 VALUES (1, 'Star Gardens', 2024, 'comic', 1, true);
               WITH e AS (INSERT INTO editions ("mediaId", family) VALUES (1, 'image') RETURNING id),
                    i AS (INSERT INTO items ("mediaId", "editionId", monitored, title, "airDate")
                          SELECT 1, id, v.m, v.t, v.d::date FROM e,
                            (VALUES (true, 'First', '2024-03-05'), (false, 'Second', '2024-03-12'),
                                    (true, 'Undated', NULL), (true, 'Later', '2024-04-02')) AS v(m, t, d)
                          RETURNING id, title)
               INSERT INTO comic_issues ("itemId", "mediaId", kind, "sortNumber", label)
                 SELECT id, 1, 'issue', row_number() OVER (ORDER BY id), row_number() OVER (ORDER BY id)::text FROM i"#,
        )
        .execute(&db)
        .await
        .unwrap();
        let params = |media_type, monitored_only| Calendar {
            start: Some("2024-03-01".into()),
            end: Some("2024-03-31".into()),
            media_type,
            monitored_only,
            requested_by_me: false,
        };
        let all = calendar(
            &db,
            &params(None, false),
            &Visibility::in_libs(vec![1]),
            &Kinds::all(),
            Some(1),
        )
        .await
        .unwrap();
        let got: Vec<_> = all
            .iter()
            .map(|e| {
                (
                    e["type"].as_str(),
                    e["event"].as_str(),
                    e["date"].as_str(),
                    e["issueNumber"].as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (
                    Some("comic"),
                    Some("release"),
                    Some("2024-03-05"),
                    Some("1")
                ),
                (
                    Some("comic"),
                    Some("release"),
                    Some("2024-03-12"),
                    Some("2")
                ),
            ]
        );
        assert_eq!(all[0]["hasFile"], false);
        let monitored = calendar(
            &db,
            &params(Some(MediaKind::Comic), true),
            &Visibility::in_libs(vec![1]),
            &Kinds::all(),
            Some(1),
        )
        .await
        .unwrap();
        assert_eq!(monitored.len(), 1);
        let none = calendar(
            &db,
            &params(Some(MediaKind::Movie), false),
            &Visibility::in_libs(vec![1]),
            &Kinds::all(),
            Some(1),
        )
        .await
        .unwrap();
        assert!(none.is_empty());
    }
}
