use crate::{
    http::kinds::Kinds,
    libraries::Visibility,
    media::books,
    metadata::books::series::{collection_of_ids_listing, held_listed, number, series_ids},
    state::AppState,
};
use fliks_domain::media::kind::MediaKind;
use serde_json::{Value, json};
use sqlx::PgPool;

/// Largest volume number `missingPositions` reaches, so a stray `position` cannot build a huge list.
const MAX_MISSING: i64 = 10_000;

/// A whole number as an integer, so a position reads `1` whether it came from SQL or from here.
pub(crate) fn num(f: f64) -> Value {
    if f.fract() == 0.0 && f.abs() < 1e15 {
        json!(f as i64)
    } else {
        json!(f)
    }
}

/// `books-api.md` A7.
pub async fn list(
    db: &PgPool,
    scope: &Visibility,
    kinds: &Kinds,
    kinds_wanted: &[MediaKind],
    q: Option<&str>,
    paging: Option<(i64, i64)>,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT jsonb_build_object('id', c.id, 'name', c.name, 'count', COUNT(*)::int,
  'maxPosition', max(COALESCE(e."positionEnd", e.position))::float8,
  'posters', COALESCE(image_urls((ARRAY_AGG(m."posterUrl" ORDER BY e.position NULLS LAST, m.id)
                       FILTER (WHERE m."posterUrl" IS NOT NULL))[1:4]), ARRAY[]::text[])) AS "json!: Value"
FROM collections c
JOIN collection_entries e ON e."collectionId" = c.id AND e."itemId" IS NULL
JOIN media m ON m.id = e."mediaId"
WHERE c.name <> '' AND media_visible(m."libraryId", m.type, m."ageRating", $1, $7, $8) AND (cardinality($2::text[]) = 0 OR m.type = ANY($2)) AND ($3::text IS NULL OR c.name ILIKE $3)
  AND m.type = ANY($6)
GROUP BY c.id ORDER BY c.name ASC, c.id ASC LIMIT $4 OFFSET $5"#,
        &scope.libs,
        &kinds_wanted.iter().map(|k| k.as_str().to_owned()).collect::<Vec<_>>(),
        q.map(fliks_domain::media::search::contains_pattern),
        paging.map(|p| p.0),
        paging.map(|p| p.1),
        &kinds.names(),
        scope.max_age,
        scope.unrated
    )
    .fetch_all(db)
    .await
}

/// The integers `1..max` no entry covers (`books.md` rule 16); each span is `(position, end)`.
fn missing_positions(spans: &[(f64, f64)]) -> Vec<i64> {
    let max = spans.iter().map(|s| s.1).fold(0.0, f64::max);
    let max = max.floor().min(MAX_MISSING as f64) as i64;
    (1..=max)
        .filter(|n| {
            let n = *n as f64;
            !spans.iter().any(|(a, b)| *a <= n && n <= *b)
        })
        .collect()
}

/// The positions the series listing has and no book holds, when the collection holds a series id of a
/// plugin that answers; `None` falls back on the owned positions.
async fn listed_missing(
    st: &AppState,
    collection: i32,
    external_ids: &Value,
    vis: &Visibility,
) -> sqlx::Result<Option<Vec<Value>>> {
    let Some(listing) = collection_of_ids_listing(st, external_ids).await else {
        return Ok(None);
    };
    let (work_ns, volumes) = listing;
    let Ok(lang) = st.metadata.lang.resolve(None).await else {
        return Ok(None);
    };
    let mut missing: Vec<f64> = vec![];
    for v in &volumes {
        let Some(n) = number(&v.position) else {
            continue;
        };
        let held = match held_listed(st, work_ns, v, Some(collection), &lang)
            .await?
            .1
        {
            Some(h) => h.readable_in(&st.db, vis).await?,
            None => None,
        };
        if held.is_none() && !missing.contains(&n) {
            missing.push(n);
        }
    }
    missing.sort_by(f64::total_cmp);
    Ok(Some(missing.into_iter().map(num).collect()))
}

/// Whether an empty collection still shows: it holds a series id and no book at all, or the caller watches it.
async fn listed_unowned(st: &AppState, id: i32, uid: i32) -> sqlx::Result<bool> {
    let listed = !series_ids(st, &st.db, &[id]).await?.is_empty();
    sqlx::query_scalar(
        r#"SELECT ($3 AND NOT EXISTS (SELECT 1 FROM collection_entries e JOIN media m ON m.id = e."mediaId"
                                      WHERE e."collectionId" = $1 AND m.type = 'book'))
               OR EXISTS (SELECT 1 FROM series_watches w WHERE w."collectionId" = $1 AND w."userId" = $2)"#,
    )
    .bind(id)
    .bind(uid)
    .bind(listed)
    .fetch_one(&st.db)
    .await
}

/// `books-api.md` A8; `None` when the collection has no entry the caller can read.
pub async fn detail(
    st: &AppState,
    id: i32,
    uid: i32,
    vis: &Visibility,
    kinds: &Kinds,
) -> Result<Option<Value>, sqlx::Error> {
    let db = &st.db;
    let Some(head) = sqlx::query!(
        r#"SELECT c.name AS "name!",
  COALESCE((SELECT jsonb_agg(jsonb_build_object('provider', x.provider, 'value', x.value) ORDER BY x.provider)
            FROM collection_external_ids x WHERE x."collectionId" = c.id), '[]'::jsonb) AS "external_ids!: Value"
FROM collections c WHERE c.id = $1"#,
        id
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(None);
    };
    let rows = sqlx::query!(
        r#"SELECT m.id AS "media_id!", e.position::float8 AS position, e."positionEnd"::float8 AS position_end,
  e."positionLabel" AS position_label
FROM collection_entries e JOIN media m ON m.id = e."mediaId"
LEFT JOIN media_release_dates d ON d."mediaId" = m.id AND d."editionId" IS NULL AND d.kind = 'release'
WHERE e."collectionId" = $1 AND e."itemId" IS NULL AND media_visible(m."libraryId", m.type, m."ageRating", $2, $4, $5)
  AND m.type = ANY($3)
ORDER BY e.position ASC NULLS LAST, d.date ASC NULLS LAST, m.year ASC NULLS LAST, m.id ASC"#,
        id,
        &vis.libs,
        &kinds.names(),
        vis.max_age,
        vis.unrated
    )
    .fetch_all(db)
    .await?;
    if rows.is_empty() && !listed_unowned(st, id, uid).await? {
        return Ok(None);
    }
    let ids: Vec<i32> = rows.iter().map(|r| r.media_id).collect();
    let mut media = books::summaries(db, &ids, Some(uid), vis).await?;
    let spans: Vec<(f64, f64)> = rows
        .iter()
        .filter_map(|r| r.position.map(|p| (p, r.position_end.unwrap_or(p))))
        .collect();
    let missing = match listed_missing(st, id, &head.external_ids, vis).await? {
        Some(m) => m,
        None => missing_positions(&spans)
            .into_iter()
            .map(Value::from)
            .collect(),
    };
    let mut next_up = None;
    let entries: Vec<Value> = rows
        .into_iter()
        .filter_map(|r| {
            let m = media.remove(&r.media_id)?;
            if next_up.is_none() && m["watched"] == false {
                next_up = Some(r.media_id);
            }
            Some(json!({
                "position": r.position.map(num), "positionEnd": r.position_end.map(num),
                "positionLabel": r.position_label, "media": m,
            }))
        })
        .collect();
    Ok(Some(json!({
        "id": id, "name": head.name, "externalIds": head.external_ids, "entries": entries,
        "missingPositions": missing, "nextUp": next_up,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_covers_its_volumes_and_a_fraction_covers_none() {
        let spans = [(1.0, 3.0), (5.0, 5.0), (6.5, 6.5)];
        assert_eq!(missing_positions(&spans), vec![4, 6]);
        assert!(missing_positions(&[]).is_empty());
        assert_eq!(missing_positions(&[(0.0, 0.0)]), Vec::<i64>::new());
        assert_eq!(missing_positions(&[(1e9, 1e9)]).len(), MAX_MISSING as usize);
    }

    #[sqlx::test(migrations = false)]
    async fn missing_positions_come_from_the_listing_and_fall_back_when_it_is_down(db: PgPool) {
        use crate::metadata::books::{
            route_tests::{declare, sample},
            tests::state,
        };
        crate::db::migrate(&db).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'B', '["book"]');
               INSERT INTO media (id, title, type, "libraryId") VALUES (1, 'One', 'book', 1), (2, 'Three', 'book', 1);
               INSERT INTO collections (id, name) VALUES (1, 'Cycle');
               INSERT INTO collection_external_ids ("collectionId", provider, value) VALUES (1, 'fliks.sample:series', '9');
               INSERT INTO collection_entries ("collectionId", "mediaId", position) VALUES (1, 1, 1), (1, 2, 3);"#,
        )
        .execute(&db)
        .await
        .unwrap();
        let (mut f, _, _) = sample();
        f.listings.insert(
            "9".into(),
            json!([{"externalId": "1", "position": "1"}, {"externalId": "2", "position": "2"},
                   {"externalId": "6", "position": "4"}]),
        );
        let st = state(&db, vec![f]);
        declare(&st).await;
        sqlx::query("INSERT INTO media_external_ids (\"mediaId\", kind, provider, value) VALUES (1, 'book', 'fliks.sample:work', '1')")
            .execute(&db)
            .await
            .unwrap();
        let ask = async |st: &AppState| {
            detail(st, 1, 1, &Visibility::in_libs(vec![1]), &Kinds::all())
                .await
                .unwrap()
                .unwrap()["missingPositions"]
                .clone()
        };
        assert_eq!(
            ask(&st).await,
            json!([2, 4]),
            "the listing names the volumes no book holds"
        );
        let down = state(&db, vec![]);
        declare(&down).await;
        assert_eq!(
            ask(&down).await,
            json!([2]),
            "the owned positions answer when the plugin is down"
        );
    }
}
