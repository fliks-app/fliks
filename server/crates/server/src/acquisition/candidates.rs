//! The candidates read of rule 31: the wanted targets of the monitored library, paged by keyset.
use super::*;
use crate::http::AppError;

pub(super) fn want(m: &MediaRow, d: Option<Decision>, files: &Files) -> Option<t::Want> {
    let Some(Decision::Window { mode, .. }) = d else {
        return None;
    };
    let (allowed, langs) = m.allowed();
    let res_only = mode != Mode::Missing && m.qp_res_only == Some(true);
    let quals: Vec<Option<&str>> = files.iter().map(|f| f.as_deref()).collect();
    Some(t::Want {
        family: m.family().into(),
        language: m.want_language.clone(),
        decision: match mode {
            Mode::Missing => t::WantDecision::Missing,
            Mode::Upgrade => t::WantDecision::Upgrade,
            Mode::Skip => t::WantDecision::Skip,
        },
        allowed_quality_ids: allowed.into_iter().collect(),
        allowed_language_ids: langs.into_iter().collect(),
        min_resolution: if res_only {
            max_resolution_from_quality_strings(&quals)
        } else {
            0
        },
        resolution_upgrade_only: res_only,
    })
}

/// The target of the whole work; callers add the `scope` of a group or an item.
pub(super) fn target(m: &MediaRow, d: Option<Decision>, files: &Files) -> Option<t::Target> {
    if m.library_id.is_none() {
        tracing::warn!(
            "candidate #{} \"{}\" dropped — no library id on the loaded media",
            m.id,
            m.title
        );
        return None;
    }
    Some(t::Target {
        language: m.want_language.clone(),
        year: m.year.map(|y| y as u32),
        runtime_minutes: m.runtime.map(|r| r as u32),
        want: want(m, d, files),
        ..m.base_target(m.family().into())?
    })
}

/// Sets the unit of a target and the numbers release names use for it; a special adds the names
/// release groups give it (`plugins.md` rule 31).
pub(super) fn set_scope(
    tg: &mut t::Target,
    unit: t::Unit,
    scene: &Mapping,
    special: Option<&Special>,
) {
    let aired = &unit.ref_;
    if let (Some(sp), Some(0), Some(n)) = (special, aired.group, aired.number) {
        tg.search_units = special_units(sp, aired, n as i64, scene);
        tg.scope = vec![unit];
        return;
    }
    tg.search_units = match (scene, aired.group) {
        (Mapping::Mapped(map), Some(season)) => {
            let episode = aired.number.map(|n| n as i64);
            let absolute = episode
                .and_then(|e| map.absolute_of(i64::from(season), e))
                .map(|a| a as f64);
            map.scene_units(i64::from(season), episode)
                .into_iter()
                .map(|(s, e)| t::UnitRef {
                    group: Some(s as u32),
                    number: e.map(|n| n as f64),
                    end_number: None,
                    label: None,
                    absolute,
                })
                .collect()
        }
        _ => vec![aired.clone()],
    };
    tg.scope = vec![unit];
}

/// The special by its stored title, its English title, its scene number, then the season or
/// Christmas it aired after.
fn special_units(sp: &Special, aired: &t::UnitRef, n: i64, scene: &Mapping) -> Vec<t::UnitRef> {
    let labelled = |label: String| t::UnitRef {
        label: Some(label),
        ..aired.clone()
    };
    let mut out = vec![aired.clone()];
    let local = sp.titles.first().map(|t| t.to_lowercase());
    out.extend(
        sp.titles
            .iter()
            .skip(1)
            .filter(|t| Some(t.to_lowercase()) != local)
            .map(|t| labelled(t.clone())),
    );
    if let Mapping::Mapped(map) = scene {
        out.extend(
            map.special_scene_units(n)
                .into_iter()
                .map(|(s, e)| t::UnitRef {
                    group: Some(s as u32),
                    number: Some(e as f64),
                    end_number: None,
                    label: None,
                    absolute: None,
                }),
        );
    }
    match (sp.christmas, sp.alone, sp.season) {
        (true, ..) => out.push(labelled("Christmas".into())),
        (false, true, Some(s)) => out.push(labelled(format!("S{s:02} Special"))),
        _ => {}
    }
    out
}

/// The special `number` of a series, placed against its seasons; `None` for an unknown one.
pub(super) async fn special(
    db: &PgPool,
    media_id: i32,
    number: i64,
) -> sqlx::Result<Option<Special>> {
    let (specials, seasons) = aired_specials(db, media_id).await?;
    Ok(Special::of(number, &specials, &seasons))
}

pub(super) type AiredSpecials = (Vec<AiredSpecial>, Vec<AiredSeason>);

/// The specials of a series with their titles and air dates, and its regular seasons.
pub(super) async fn aired_specials(db: &PgPool, media_id: i32) -> sqlx::Result<AiredSpecials> {
    type Row = (i32, Option<String>, Option<String>, Option<NaiveDate>);
    let specials: Vec<Row> = sqlx::query_as(
        r#"SELECT i."number", i.title, i."englishTitle", i."airDate"
           FROM items i JOIN item_groups g ON g.id = i."groupId"
           WHERE g."mediaId" = $1 AND g."number" = 0 AND i."number" IS NOT NULL"#,
    )
    .bind(media_id)
    .fetch_all(db)
    .await?;
    let seasons: Vec<(i32, Option<NaiveDate>, Option<i32>)> = sqlx::query_as(
        r#"SELECT g."number", min(i."airDate"), max(i."number")
           FROM item_groups g JOIN items i ON i."groupId" = g.id
           WHERE g."mediaId" = $1 AND g."number" > 0 GROUP BY g."number""#,
    )
    .bind(media_id)
    .fetch_all(db)
    .await?;
    let specials = specials
        .into_iter()
        .map(|(number, title, english, air)| AiredSpecial {
            number: i64::from(number),
            titles: [title, english]
                .into_iter()
                .flatten()
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .collect(),
            air,
        })
        .collect();
    let seasons = seasons
        .into_iter()
        .map(|(number, first, last)| AiredSeason {
            number: i64::from(number),
            first,
            last: i64::from(last.unwrap_or(0)),
        })
        .collect();
    Ok((specials, seasons))
}

/// A group (a season) as a unit; `count` is its items.
pub(super) fn group_unit(id: i32, number: i32, count: i64) -> t::Unit {
    t::Unit {
        ref_: t::UnitRef {
            group: Some(number as u32),
            number: None,
            end_number: None,
            label: None,
            absolute: None,
        },
        group_id: Some(id as u32),
        item_id: None,
        title: None,
        air_date: None,
        unit_count: Some(count as u32),
        isrc: None,
        duration_ms: None,
    }
}

/// An item (an episode) of group `(id, number)` as a unit; `count` is the items of the group.
pub(super) fn item_unit(group: (i32, i32), e: &EpisodeRow, count: i64) -> t::Unit {
    t::Unit {
        ref_: t::UnitRef {
            group: Some(group.1 as u32),
            number: Some(f64::from(e.episode_number)),
            end_number: e.end_episode_number.map(f64::from),
            label: None,
            absolute: None,
        },
        item_id: Some(e.id as u32),
        title: e.title.clone(),
        air_date: e.air_date.map(|d| d.to_string()),
        ..group_unit(group.0, group.1, count)
    }
}

pub(super) async fn season_row(
    db: &PgPool,
    where_: &str,
    a: i32,
    b: Option<i32>,
) -> sqlx::Result<Option<(i32, i32, i32, bool)>> {
    let sql =
        format!(r#"SELECT id, "mediaId", "number", monitored FROM item_groups WHERE {where_}"#);
    let mut q = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(a);
    if let Some(b) = b {
        q = q.bind(b);
    }
    q.fetch_optional(db).await
}

/// `media.acquisitionContext`: null for unknown media, no library, or a scope of another media;
/// `family` and `language` pick the want of a book.
pub async fn context(
    st: &AppState,
    media_id: u32,
    family: Option<Family>,
    language: Option<String>,
    season_id: Option<u32>,
    episode_id: Option<u32>,
) -> Result<Option<t::Target>, HostError> {
    let db = &st.db;
    let Some(m) = media(db, media_id as i32).await.map_err(db_err)? else {
        return Ok(None);
    };
    wished(m.kind, family)?;
    let language = book_language(m.kind, family, language.as_deref())?;
    if m.library_id.is_none() {
        return Ok(None);
    }
    if m.kind == MediaKind::Comic {
        return super::comic::context(db, &m, season_id, episode_id)
            .await
            .map_err(db_err);
    }
    if m.kind == MediaKind::Podcast {
        return super::podcast::context(db, &m, season_id, episode_id)
            .await
            .map_err(db_err);
    }
    if m.kind == MediaKind::Album {
        return super::album::context(db, &m, season_id, episode_id)
            .await
            .map_err(db_err);
    }
    if m.kind == MediaKind::Book {
        return super::book::context(db, &m, family, language.as_deref(), season_id, episode_id)
            .await
            .map_err(db_err);
    }
    context_of(st, m, season_id, episode_id)
        .await
        .map_err(db_err)
}

async fn context_of(
    st: &AppState,
    m: MediaRow,
    season_id: Option<u32>,
    episode_id: Option<u32>,
) -> sqlx::Result<Option<t::Target>> {
    let db = &st.db;
    let (mut season, mut episode) = (None, None);
    if let Some(eid) = episode_id {
        let e: Option<EpisodeRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            r#"{EPISODE_SELECT} WHERE id = $1 AND "groupId" IS NOT NULL"#
        )))
        .bind(eid as i32)
        .fetch_optional(db)
        .await?;
        let Some(e) = e else { return Ok(None) };
        let s = season_row(db, "id = $1", e.season_id, None).await?;
        let Some(s) = s.filter(|s| s.1 == m.id) else {
            return Ok(None);
        };
        season = Some(s);
        episode = Some(e);
    } else if let Some(sid) = season_id {
        let s = season_row(db, "id = $1", sid as i32, None).await?;
        let Some(s) = s.filter(|s| s.1 == m.id) else {
            return Ok(None);
        };
        season = Some(s);
    }
    let files = files_for(db, &m, season.map(|s| s.0), episode.as_ref()).await?;
    let whole_series = m.kind.has_seasons() && season.is_none() && episode.is_none();
    let decision = (!whole_series).then(|| classify(&m, &files));
    let Some(mut tg) = target(&m, decision, &files) else {
        return Ok(None);
    };
    if let Some((sid, _, number, _)) = season {
        let count: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM items WHERE "groupId" = $1"#)
            .bind(sid)
            .fetch_one(db)
            .await?;
        let unit = match &episode {
            Some(e) => item_unit((sid, number), e, count),
            None => group_unit(sid, number, count),
        };
        let scene = crate::scene::for_media(st, m.id).await?;
        let sp = match (&episode, number) {
            (Some(e), 0) => special(db, m.id, i64::from(e.episode_number)).await?,
            _ => None,
        };
        set_scope(&mut tg, unit, &scene, sp.as_ref());
    }
    Ok(Some(tg))
}

pub(super) fn available(m: &MediaRow, today: NaiveDate) -> bool {
    let le = |d: Option<NaiveDate>| d.is_some_and(|d| d <= today);
    match m.minimum_availability.as_deref() {
        Some("announced") => true,
        Some("inCinemas") => le(m.in_cinemas),
        Some("released") => {
            le(m.digital_release)
                || le(m.physical_release)
                || m.in_cinemas
                    .and_then(|d| d.checked_add_days(Days::new(90)))
                    .is_some_and(|d| d <= today)
                || le(m.release_date)
                || m.status == "released"
        }
        _ => true,
    }
}

pub(super) struct EpTarget {
    media: MediaRow,
    season: (i32, i32),
    episode: EpisodeRow,
    files: Files,
    decision: Decision,
}

/// The wire names of the video kinds with (`seasonal`) or without seasons.
fn kind_names(seasonal: bool) -> Vec<&'static str> {
    MediaKind::ALL
        .into_iter()
        .filter(|k| k.has_seasons() == seasonal && k.families().contains(&Family::Video))
        .map(MediaKind::as_str)
        .collect()
}

/// The wanted ungrouped items: the whole work of a kind without seasons.
pub(super) async fn ungrouped_targets(
    db: &PgPool,
    ids: Option<&[i32]>,
) -> sqlx::Result<Vec<(MediaRow, Files, Decision)>> {
    let rows: Vec<MediaRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"{} WHERE m.monitored AND m.type = ANY($2)
             AND (NOT EXISTS (SELECT 1 FROM item_parts p JOIN items i ON i.id = p."itemId"
                              WHERE i."mediaId" = m.id AND i."groupId" IS NULL)
                  OR qp."upgradeAllowed")
             AND ($1::int[] IS NULL OR m.id = ANY($1)) ORDER BY m.id"#,
        media_select()
    )))
    .bind(ids)
    .bind(kind_names(false))
    .fetch_all(db)
    .await?;
    let mids: Vec<i32> = rows.iter().map(|m| m.id).collect();
    let mut files = qualities_by(db, false, &mids).await?;
    Ok(rows
        .into_iter()
        .filter_map(|m| {
            let f: Files = files
                .remove(&m.id)
                .unwrap_or_default()
                .into_iter()
                .map(Some)
                .collect();
            let d = classify(&m, &f);
            (!excluded(d)).then_some((m, f, d))
        })
        .collect())
}

/// The wanted items of the groups of a kind with seasons.
pub(super) async fn grouped_targets(
    db: &PgPool,
    ids: Option<&[i32]>,
    today: NaiveDate,
) -> sqlx::Result<Vec<EpTarget>> {
    let rows: Vec<(i32, i32, i32, i32)> = sqlx::query_as(
        r#"SELECT ep.id, s.id, s."number", m.id FROM items ep
             JOIN item_groups s ON s.id = ep."groupId" JOIN media m ON m.id = s."mediaId"
             LEFT JOIN wants w ON w."mediaId" = m.id AND w.family = 'video'
             LEFT JOIN quality_profiles qp ON qp.id = w."qualityProfileId"
            WHERE m.monitored AND m.type = ANY($3) AND s.monitored AND ep.monitored
              AND ep."airDate" IS NOT NULL AND ep."airDate" <= $1
              AND (NOT EXISTS (SELECT 1 FROM item_parts ip WHERE ip."itemId" = ep.id)
                   OR (EXISTS (SELECT 1 FROM item_parts p WHERE p."itemId" = ep.id AND NOT EXISTS (SELECT 1 FROM item_parts q JOIN items j ON j.id = q."itemId" WHERE q."mediaFileId" = p."mediaFileId" AND j."number" < ep."number"))
                       AND qp."upgradeAllowed"))
              AND ($2::int[] IS NULL OR m.id = ANY($2))
            ORDER BY ep.id"#,
    )
    .bind(today)
    .bind(ids)
    .bind(kind_names(true))
    .fetch_all(db)
    .await?;
    let eids: Vec<i32> = rows.iter().map(|r| r.0).collect();
    let mut mids: Vec<i32> = rows.iter().map(|r| r.3).collect();
    mids.sort_unstable();
    mids.dedup();
    let mut episodes: HashMap<i32, EpisodeRow> = sqlx::query_as::<_, EpisodeRow>(
        sqlx::AssertSqlSafe(format!("{EPISODE_SELECT} WHERE id = ANY($1)")),
    )
    .bind(&eids)
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|e| (e.id, e))
    .collect();
    let medias: HashMap<i32, MediaRow> = sqlx::query_as::<_, MediaRow>(sqlx::AssertSqlSafe(
        format!("{} WHERE m.id = ANY($1)", media_select()),
    ))
    .bind(&mids)
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|m| (m.id, m))
    .collect();
    let with_file: Vec<i32> = episodes
        .values()
        .filter(|e| e.has_file)
        .map(|e| e.id)
        .collect();
    let mut files = qualities_by(db, true, &with_file).await?;
    let mut out = vec![];
    for (eid, sid, snum, mid) in rows {
        let (Some(e), Some(m)) = (episodes.remove(&eid), medias.get(&mid)) else {
            continue;
        };
        let files: Files = if e.has_file {
            vec![best(files.remove(&e.id).unwrap_or_default())]
        } else {
            vec![]
        };
        let decision = classify(m, &files);
        if !excluded(decision) {
            out.push(EpTarget {
                media: m.clone(),
                season: (sid, snum),
                episode: e,
                files,
                decision,
            });
        }
    }
    Ok(out)
}

pub(super) async fn count_by_season(
    db: &PgPool,
    ids: &[i32],
    unaired_after: Option<NaiveDate>,
) -> sqlx::Result<HashMap<i32, i64>> {
    let rows: Vec<(i32, i64)> = sqlx::query_as(
        r#"SELECT "groupId", count(*) FROM items WHERE "groupId" = ANY($1)
             AND ($2::date IS NULL OR "airDate" IS NULL OR "airDate" > $2) GROUP BY "groupId""#,
    )
    .bind(ids)
    .bind(unaired_after)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Media scanned per step of a page: bounds what one `candidates` call loads.
pub(super) const BATCH: usize = 100;

pub(super) type Key = (u32, u32, u32);

pub(super) fn key(tg: &t::Target) -> Key {
    let unit = tg.scope.first();
    (
        tg.media_id,
        unit.and_then(|u| u.group_id).unwrap_or(0),
        unit.and_then(|u| u.item_id).unwrap_or(0),
    )
}

pub(super) fn parse_cursor(c: &str) -> Option<Key> {
    let mut p = c.trim().split('.').map(|n| n.parse::<u32>().ok());
    Some((p.next()??, p.next()??, p.next()??))
}

/// The ids of the next monitored media from `from`, in order.
pub(super) async fn media_batch(
    db: &PgPool,
    from: i32,
    ids: Option<&[i32]>,
    kind: Option<MediaKind>,
) -> sqlx::Result<Vec<i32>> {
    let kind = kind.map(MediaKind::as_str);
    sqlx::query_scalar(
        r#"SELECT id FROM media WHERE monitored AND id >= $1 AND ($2::int[] IS NULL OR id = ANY($2))
             AND ($3::text IS NULL OR type = $3) ORDER BY id LIMIT $4"#,
    )
    .bind(from)
    .bind(ids)
    .bind(kind)
    .bind(BATCH as i64)
    .fetch_all(db)
    .await
}

/// What a search asked for `(group, item)` of the media is for: the unit itself, or each open target of a whole album.
pub async fn unit_targets(
    st: &AppState,
    id: i32,
    family: Option<Family>,
    language: Option<String>,
    (group, item): (Option<u32>, Option<u32>),
) -> Result<Vec<t::Target>, AppError> {
    let is_album: bool = sqlx::query_scalar("SELECT type = 'album' FROM media WHERE id = $1")
        .bind(id)
        .fetch_one(&st.db)
        .await?;
    if is_album && item.is_none() && group.is_none() {
        return Ok(album_targets(&st.db, id).await?);
    }
    Ok(context(st, id as u32, family, language, group, item)
        .await
        .map_err(|e| AppError::bad_request(e.message))?
        .into_iter()
        .collect())
}

/// The open targets of one album: one per open track of every edition, or the album itself.
pub async fn album_targets(db: &PgPool, id: i32) -> sqlx::Result<Vec<t::Target>> {
    super::album::targets(db, &[id], Utc::now().date_naive()).await
}

/// The ungrouped items, group packs and grouped items wanted among `ids`, and the wants of books.
pub(super) async fn targets_for(
    db: &PgPool,
    ids: &[i32],
    kind: Option<MediaKind>,
    family: Option<Family>,
    on: NaiveDate,
) -> sqlx::Result<Vec<t::Target>> {
    let mut targets = vec![];
    if kind.is_none_or(|k| k == MediaKind::Book) && family != Some(Family::Video) {
        targets = super::book::targets(db, ids, family, on).await?;
    }
    if kind.is_none_or(|k| k == MediaKind::Comic) && family.is_none_or(|f| f == Family::Image) {
        targets.extend(super::comic::targets(db, ids, on).await?);
    }
    if kind.is_none_or(|k| k == MediaKind::Album) && family.is_none_or(|f| f == Family::Audio) {
        targets.extend(super::album::targets(db, ids, on).await?);
    }
    if kind.is_none_or(|k| k == MediaKind::Podcast) && family.is_none_or(|f| f == Family::Audio) {
        targets.extend(super::podcast::targets(db, ids, on).await?);
    }
    if family.is_some_and(|f| f != Family::Video) {
        targets.sort_by_key(key);
        return Ok(targets);
    }
    let ids = Some(ids);
    let today = Utc::now().date_naive();
    if kind.is_none_or(|k| !k.has_seasons()) {
        for (m, files, d) in ungrouped_targets(db, ids).await? {
            if available(&m, on) {
                targets.extend(target(&m, Some(d), &files));
            }
        }
    }
    if kind.is_none_or(MediaKind::has_seasons) {
        let eps: Vec<EpTarget> = grouped_targets(db, ids, today)
            .await?
            .into_iter()
            .filter(|e| e.episode.air_date.is_none_or(|d| d <= on))
            .collect();
        let mut by_season: BTreeMap<i32, Vec<&EpTarget>> = BTreeMap::new();
        for e in &eps {
            by_season.entry(e.season.0).or_default().push(e);
        }
        let season_ids: Vec<i32> = by_season.keys().copied().collect();
        let totals = count_by_season(db, &season_ids, None).await?;
        let unaired = count_by_season(db, &season_ids, Some(today)).await?;
        let mut scenes: HashMap<i32, Mapping> = HashMap::new();
        for e in &eps {
            if let std::collections::hash_map::Entry::Vacant(v) = scenes.entry(e.media.id) {
                v.insert(crate::scene::stored_mapping(db, e.media.id).await?);
            }
        }
        for (sid, group) in by_season.iter().filter(|(_, g)| g.len() >= 2) {
            if unaired.get(sid).copied().unwrap_or(0) > 0 {
                continue;
            }
            let total = totals.get(sid).copied().unwrap_or(group.len() as i64);
            if (group.len() as f64) < total as f64 * PACK_MIN_SHARE {
                continue;
            }
            let files: Files = if group.iter().all(|e| !e.files.is_empty()) {
                vec![
                    group
                        .iter()
                        .map(|e| e.files[0].clone())
                        .min_by_key(|q| rank_from_quality_string(q.as_deref()))
                        .flatten(),
                ]
            } else {
                vec![]
            };
            let m = &group[0].media;
            let d = classify(m, &files);
            if excluded(d) {
                continue;
            }
            if let Some(mut tg) = target(m, Some(d), &files) {
                let unit = group_unit(*sid, group[0].season.1, total);
                set_scope(&mut tg, unit, &scenes[&m.id], None);
                targets.push(tg);
            }
        }
        let mut aired: HashMap<i32, AiredSpecials> = HashMap::new();
        for e in eps.iter().filter(|e| e.season.1 == 0) {
            if let std::collections::hash_map::Entry::Vacant(v) = aired.entry(e.media.id) {
                v.insert(aired_specials(db, e.media.id).await?);
            }
        }
        for e in &eps {
            if let Some(mut tg) = target(&e.media, Some(e.decision), &e.files) {
                let count = totals.get(&e.season.0).copied().unwrap_or(1);
                let unit = item_unit(e.season, &e.episode, count);
                let sp = aired.get(&e.media.id).and_then(|(specials, seasons)| {
                    Special::of(i64::from(e.episode.episode_number), specials, seasons)
                });
                set_scope(&mut tg, unit, &scenes[&e.media.id], sp.as_ref());
                targets.push(tg);
            }
        }
    }
    targets.sort_by_key(key);
    Ok(targets)
}

/// `acquisition.candidates`: ungrouped items, group packs and grouped items, sorted, paged by keyset:
/// the cursor names the last item returned. `on` is the validated `availableOn`; a kind or family the
/// host does not serve has no wants.
pub async fn candidates(
    db: &PgPool,
    q: t::CandidatesQuery,
    on: NaiveDate,
) -> sqlx::Result<t::CandidatesPage> {
    let empty = || t::CandidatesPage {
        items: vec![],
        cursor: None,
    };
    let kind = match q.kind.as_deref().map(MediaKind::parse) {
        Some(None) => {
            tracing::debug!(kind = ?q.kind, "candidates: kind not served, empty page");
            return Ok(empty());
        }
        parsed => parsed.flatten(),
    };
    let family = q.family.map(Family::from);
    let limit = q.limit.clamp(1, MAX_LIMIT) as usize;
    let ids: Option<Vec<i32>> = q
        .media_ids
        .as_ref()
        .map(|v| v.iter().map(|i| *i as i32).collect::<Vec<_>>())
        .filter(|v| !v.is_empty());
    let after = q.cursor.as_deref().and_then(parse_cursor);
    let mut from = after.map_or(0, |k| k.0 as i32);
    let mut items: Vec<t::Target> = vec![];
    let mut exhausted = false;
    while items.len() <= limit {
        let batch = media_batch(db, from, ids.as_deref(), kind).await?;
        let Some(last) = batch.last() else {
            exhausted = true;
            break;
        };
        from = last + 1;
        let full = batch.len() == BATCH;
        let found = targets_for(db, &batch, kind, family, on).await?;
        items.extend(
            found
                .into_iter()
                .filter(|tg| after.is_none_or(|a| key(tg) > a)),
        );
        if !full {
            exhausted = true;
            break;
        }
    }
    // The cursor names a key: the targets of one key (the wants of a book) are never split.
    let mut cut = limit.min(items.len());
    while cut > 0 && cut < items.len() && key(&items[cut]) == key(&items[cut - 1]) {
        cut -= 1;
    }
    if cut == 0 && !items.is_empty() {
        cut = items
            .iter()
            .take_while(|n| key(n) == key(&items[0]))
            .count();
    }
    let more = cut < items.len() || !exhausted;
    items.truncate(cut);
    let cursor = items
        .last()
        .filter(|_| more)
        .map(key)
        .map(|(m, s, e)| format!("{m}.{s}.{e}"));
    Ok(t::CandidatesPage { cursor, items })
}
