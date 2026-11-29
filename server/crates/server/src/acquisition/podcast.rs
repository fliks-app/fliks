//! The podcasts of rule 31: the wanted episodes of a show as targets, one episode per target.
use super::book::{WantRow, pick, wants};
use super::*;

/// An episode of a show with what a target reads of it.
#[derive(FromRow)]
struct EpisodeRow {
    item_id: i32,
    title: Option<String>,
    air_date: Option<NaiveDate>,
    number: Option<i32>,
    duration_seconds: Option<i32>,
    has_file: bool,
}

const SELECT: &str = r#"SELECT i.id AS item_id, i.title, i."airDate" AS air_date, e.number,
    e."durationSeconds" AS duration_seconds,
    EXISTS (SELECT 1 FROM item_parts p WHERE p."itemId" = i.id) AS has_file
  FROM items i JOIN podcast_episodes e ON e."itemId" = i.id"#;

impl EpisodeRow {
    fn unit(&self) -> t::Unit {
        t::Unit {
            ref_: t::UnitRef {
                group: None,
                number: self.number.map(f64::from),
                end_number: None,
                label: None,
                absolute: None,
            },
            group_id: None,
            item_id: Some(self.item_id as u32),
            title: self.title.clone(),
            air_date: self.air_date.map(|d| d.to_string()),
            unit_count: None,
            isrc: None,
            duration_ms: self
                .duration_seconds
                .and_then(|s| u32::try_from(s.saturating_mul(1000)).ok()),
        }
    }
}

async fn allowed(db: &PgPool, media: i32) -> sqlx::Result<Vec<u32>> {
    let want = pick(wants(db, media, &[Family::Audio]).await?, None);
    Ok(want.map_or_else(
        || default_allowed(Family::Audio).into_iter().collect(),
        |w: WantRow| w.allowed().into_iter().collect(),
    ))
}

fn target(m: &MediaRow, episode: Option<&EpisodeRow>, allowed: Vec<u32>) -> Option<t::Target> {
    let library_id = m.library_id?;
    let titles = resolve_search_titles(&m.search(), None);
    Some(t::Target {
        media_id: m.id as u32,
        kind: m.kind.as_str().to_owned(),
        family: t::Family::Audio,
        language: None,
        title: m.title.clone(),
        original_title: m.original_title.clone(),
        alternative_titles: m.alt(),
        creators: vec![],
        year: None,
        runtime_minutes: None,
        external_ids: m.external_ids(),
        edition_ids: vec![],
        library_id: library_id as u32,
        want: episode.map(|e| t::Want {
            decision: if e.has_file {
                t::WantDecision::Skip
            } else {
                t::WantDecision::Missing
            },
            family: t::Family::Audio,
            language: None,
            allowed_quality_ids: allowed,
            allowed_language_ids: vec![],
            min_resolution: 0,
            resolution_upgrade_only: false,
        }),
        expected_titles: titles.expected_titles,
        search_title: titles.search_title,
        scope: episode.map(|e| vec![e.unit()]).unwrap_or_default(),
        search_units: episode.map(|e| vec![e.unit().ref_]).unwrap_or_default(),
    })
}

/// `media.acquisitionContext` of a podcast: the show, or with `item_id` one of its episodes; a group
/// is none.
pub(super) async fn context(
    db: &PgPool,
    m: &MediaRow,
    group_id: Option<u32>,
    item_id: Option<u32>,
) -> sqlx::Result<Option<t::Target>> {
    if group_id.is_some() {
        return Ok(None);
    }
    let allowed = allowed(db, m.id).await?;
    let Some(item) = item_id else {
        return Ok(target(m, None, allowed));
    };
    let episode: Option<EpisodeRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"{SELECT} WHERE i.id = $1 AND i."mediaId" = $2"#
    )))
    .bind(item as i32)
    .bind(m.id)
    .fetch_optional(db)
    .await?;
    Ok(episode.and_then(|e| target(m, Some(&e), allowed)))
}

type EpisodeTarget = (
    i32,
    i32,
    Option<String>,
    Option<NaiveDate>,
    Option<i32>,
    Option<i32>,
);

/// The monitored episodes without a file, published by `on`, of the monitored shows among `ids`: one
/// target each, after one want-less target per show.
pub(super) async fn targets(
    db: &PgPool,
    ids: &[i32],
    on: NaiveDate,
) -> sqlx::Result<Vec<t::Target>> {
    let rows: Vec<EpisodeTarget> =
        sqlx::query_as(
            r#"SELECT i."mediaId", i.id, i.title, i."airDate", e.number, e."durationSeconds"
               FROM items i JOIN podcast_episodes e ON e."itemId" = i.id JOIN media m ON m.id = i."mediaId"
               WHERE m.type = 'podcast' AND m.monitored AND i.monitored AND i."mediaId" = ANY($1)
                 AND i."airDate" <= $2
                 AND EXISTS (SELECT 1 FROM wants w WHERE w."mediaId" = m.id AND w.family = 'audio')
                 AND NOT EXISTS (SELECT 1 FROM item_parts p WHERE p."itemId" = i.id)
               ORDER BY i."mediaId", i."airDate" DESC, i.id DESC"#,
        )
        .bind(ids)
        .bind(on)
        .fetch_all(db)
        .await?;
    let mut wanted: Vec<i32> = sqlx::query_scalar(
        r#"SELECT id FROM media WHERE type = 'podcast' AND monitored AND id = ANY($1) ORDER BY id"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    wanted.extend(rows.iter().map(|r| r.0));
    wanted.sort_unstable();
    wanted.dedup();
    let shows: HashMap<i32, MediaRow> = sqlx::query_as::<_, MediaRow>(sqlx::AssertSqlSafe(
        format!("{} WHERE m.id = ANY($1)", media_select()),
    ))
    .bind(&wanted)
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|m| (m.id, m))
    .collect();
    let mut allowed_of: HashMap<i32, Vec<u32>> = HashMap::new();
    let mut out = vec![];
    // Every followed show is a candidate, with no want, so a provider can list what is followed.
    for (id, m) in &shows {
        let allowed = allowed(db, *id).await?;
        out.extend(target(m, None, allowed));
    }
    for (media, item_id, title, air_date, number, duration_seconds) in rows {
        let Some(m) = shows.get(&media) else { continue };
        if let std::collections::hash_map::Entry::Vacant(v) = allowed_of.entry(media) {
            v.insert(allowed(db, media).await?);
        }
        let e = EpisodeRow {
            item_id,
            title,
            air_date,
            number,
            duration_seconds,
            has_file: false,
        };
        out.extend(target(m, Some(&e), allowed_of[&media].clone()));
    }
    Ok(out)
}

/// `releases.score` of a podcast: an enclosure is the one release of its episode, so each is allowed
/// as listed.
pub(super) fn score(releases: Vec<t::CandidateRelease>) -> Vec<t::ScoredRelease> {
    let quality = default_allowed(Family::Audio)
        .into_iter()
        .next()
        .unwrap_or(0);
    releases
        .into_iter()
        .enumerate()
        .map(|(n, r)| t::ScoredRelease {
            id: r.id,
            quality_id: quality,
            quality_name: "audio".to_owned(),
            rank: 0,
            allowed: true,
            custom_format_score: 0,
            blocklisted: r.blocked,
            languages: vec![],
            language_allowed: true,
            whole_group: false,
            coverage: None,
            size_deviation: None,
            video_codec: None,
            rejections: vec![],
            label: if n == 0 { "best" } else { "passed_over" }.to_owned(),
            lost_on: None,
        })
        .collect()
}
