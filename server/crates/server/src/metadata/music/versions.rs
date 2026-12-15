//! The other releases of an album's release group the library holds as albums (`docs/spec/music.md` rule 45).
use crate::{http::AppError, libraries::Visibility, state::AppState};
use serde_json::{Value, json};

#[derive(sqlx::FromRow)]
struct Held {
    media: i32,
    release: String,
    title: String,
    disambiguation: Option<String>,
    country: Option<String>,
    date: Option<String>,
    tracks: Option<i32>,
    discs: Option<i32>,
}

/// The versions of the group of album `media` the library holds, each with its album id (the album itself
/// included).
pub async fn versions(st: &AppState, media: i32, vis: &Visibility) -> Result<Vec<Value>, AppError> {
    let group: Option<String> = sqlx::query_scalar(
        r#"SELECT ad."releaseGroupMbid"::text FROM album_details ad JOIN media m ON m.id = ad."mediaId"
            WHERE ad."mediaId" = $1 AND ad."releaseGroupMbid" IS NOT NULL AND m."libraryId" IS NOT NULL"#,
    )
    .bind(media)
    .fetch_optional(&st.db)
    .await?;
    let Some(group) = group else {
        return Ok(vec![]);
    };
    let held: Vec<Held> = sqlx::query_as(
        r#"SELECT m.id AS media, x.value AS release, COALESCE(e.title, m.title) AS title, e.disambiguation,
                  e.country, (SELECT min(d.date)::text FROM media_release_dates d
                               WHERE d."editionId" = e.id) AS date,
                  e."trackCount" AS tracks, e."discCount" AS discs
             FROM media m JOIN album_details ad ON ad."mediaId" = m.id
             JOIN media_external_ids x ON x."mediaId" = m.id AND x.kind = 'album' AND x.provider = 'musicbrainz'
             LEFT JOIN editions e ON e."mediaId" = m.id AND e.family = 'audio'
            WHERE ad."releaseGroupMbid" = $1::uuid AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)
            ORDER BY 6 NULLS LAST, m.id"#,
    )
    .bind(&group)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(&st.db)
    .await?;
    let mut out: Vec<Value> = held
        .iter()
        .map(|h| {
            json!({"releaseId": h.release, "title": h.title, "disambiguation": h.disambiguation,
                   "country": h.country, "releaseDate": h.date, "trackCount": h.tracks,
                   "discCount": h.discs, "mediaId": h.media})
        })
        .collect();
    out.sort_by(|a, b| {
        (a["releaseDate"].as_str(), a["releaseId"].as_str())
            .cmp(&(b["releaseDate"].as_str(), b["releaseId"].as_str()))
    });
    Ok(out)
}
