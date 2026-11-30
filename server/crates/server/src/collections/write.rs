//! The one writer of a media's whole-work collections, for every kind and path
//! (`docs/spec/media-details.md` rules 16-20).
use crate::{
    media::{field_sources, service::orphans},
    metadata::books::series::series_ids,
    state::AppState,
};
use fliks_domain::{
    external_id::{ExternalProvider, Namespace},
    media::wants::same_name,
    metadata::field::{Field, collection_entries},
};
use serde_json::{Map, Value};
use sqlx::PgConnection;

/// `(position, label)` of a series position: a number is the position, anything else the label.
pub(crate) fn position(s: &str) -> (Option<String>, Option<String>) {
    let t = s.trim().replace(',', ".");
    match t.parse::<f64>() {
        Ok(n) if n.is_finite() && n >= 0.0 => (Some(n.to_string()), None),
        _ if t.is_empty() => (None, None),
        _ => (None, Some(t)),
    }
}

type At = (Option<String>, Option<String>);

/// One collection a provider record names.
#[derive(Debug, Clone, Default)]
pub struct Entry {
    pub name: String,
    /// `(namespace, id)` pairs the collection is found by.
    pub ids: Vec<(String, String)>,
    /// The entry's `id` as given, whatever its namespace: Audible and BnF answer bare ids.
    pub bare_id: Option<String>,
    pub at: At,
}

impl Entry {
    /// The entry of a `collection` element of a record.
    pub fn of(v: &Value) -> Option<Self> {
        v.is_object().then_some(())?;
        let get = |k: &str| v.get(k).and_then(Value::as_str).map(str::trim);
        let ids = match (get("namespace"), get("id")) {
            (Some(ns), Some(id)) => vec![(ns.to_owned(), id.to_owned())],
            _ => vec![],
        };
        let at = match v.get("position") {
            Some(Value::String(s)) => position(s),
            Some(Value::Number(n)) => position(&n.to_string()),
            _ => (None, None),
        };
        Some(Self {
            name: get("name").unwrap_or_default().to_owned(),
            ids,
            bare_id: get("id").map(str::to_owned),
            at,
        })
    }

    /// The entries of the `collection` key of a record (a `series` alias counts).
    pub fn of_record(rec: &Map<String, Value>) -> Vec<Self> {
        collection_entries(rec)
            .into_iter()
            .flatten()
            .filter_map(Self::of)
            .collect()
    }
}

/// A collection id some record of the book carries: its namespace, id and the entry's name.
pub(crate) struct SeenId {
    ns: String,
    id: String,
    name: String,
}

/// The collection ids (sanitised, so of an own namespace) of the entries of `records`.
pub(crate) fn seen<'a>(records: impl Iterator<Item = &'a Map<String, Value>>) -> Vec<SeenId> {
    let mut out: Vec<SeenId> = vec![];
    for e in records.filter_map(collection_entries).flatten() {
        let get = |k: &str| e.get(k).and_then(Value::as_str).map(str::trim);
        if let (Some(ns), Some(id), Some(name)) = (get("namespace"), get("id"), get("name"))
            && !name.is_empty()
            && !out.iter().any(|s| s.ns == ns && s.id == id)
        {
            out.push(SeenId {
                ns: ns.into(),
                id: id.into(),
                name: name.into(),
            });
        }
    }
    out
}

/// D5 of the plan: one `collections:<namespace>:<value>` advisory lock per id of `extra` and of the
/// media's current collections, sorted, so two finds-or-creates of one id never both create it.
async fn lock_ids(
    c: &mut PgConnection,
    media: i32,
    extra: impl Iterator<Item = &(String, String)>,
) -> sqlx::Result<()> {
    let mut keys: Vec<String> = sqlx::query_scalar(
        r#"SELECT x.provider || ':' || x.value FROM collection_entries e
           JOIN collection_external_ids x ON x."collectionId" = e."collectionId"
           WHERE e."mediaId" = $1 AND e."itemId" IS NULL"#,
    )
    .bind(media)
    .fetch_all(&mut *c)
    .await?;
    keys.extend(extra.map(|(n, v)| format!("{n}:{v}")));
    keys.sort();
    keys.dedup();
    for k in keys {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext('collections:' || $1))")
            .bind(k)
            .execute(&mut *c)
            .await?;
    }
    Ok(())
}

/// Locks, in id order, the rows of `keep` and of the media's current collections; false when one is gone.
async fn lock_rows(c: &mut PgConnection, media: i32, keep: &[i32]) -> sqlx::Result<bool> {
    let mut ids: Vec<i32> = sqlx::query_scalar(
        r#"SELECT "collectionId" FROM collection_entries WHERE "mediaId" = $1 AND "itemId" IS NULL"#,
    )
    .bind(media)
    .fetch_all(&mut *c)
    .await?;
    ids.extend_from_slice(keep);
    ids.sort_unstable();
    ids.dedup();
    let held: Vec<i32> =
        sqlx::query_scalar("SELECT id FROM collections WHERE id = ANY($1) ORDER BY id FOR UPDATE")
            .bind(&ids)
            .fetch_all(&mut *c)
            .await?;
    Ok(held.len() == ids.len())
}

fn gone(ok: bool) -> sqlx::Result<()> {
    ok.then_some(()).ok_or(sqlx::Error::RowNotFound)
}

/// The first collection holding one of these ids.
async fn by_ids(c: &mut PgConnection, ids: &[(String, String)]) -> sqlx::Result<Option<i32>> {
    for (ns, value) in ids {
        let found = sqlx::query_scalar!(
            r#"SELECT "collectionId" FROM collection_external_ids WHERE provider = $1 AND value = $2"#,
            ns,
            value
        )
        .fetch_optional(&mut *c)
        .await?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// The collection with this id, else with this name among the collections of media sharing an author
/// with `media`, else a new one; it gains the ids it lacks.
async fn find_or_create(
    c: &mut PgConnection,
    media: i32,
    name: &str,
    ids: &[(String, String)],
) -> sqlx::Result<i32> {
    let found = match by_ids(c, ids).await? {
        Some(id) => Some(id),
        None => {
            sqlx::query_scalar!(
                r#"SELECT c.id FROM collections c
                   WHERE name_key(c.name) = name_key($1) AND EXISTS (
                     SELECT 1 FROM collection_entries e
                       JOIN media_credits a ON a."mediaId" = e."mediaId" AND a.role = 'author' AND a."editionId" IS NULL
                       JOIN media_credits mine ON mine."mediaId" = $2 AND mine.role = 'author'
                         AND mine."editionId" IS NULL AND mine."personId" = a."personId"
                      WHERE e."collectionId" = c.id)
                   ORDER BY c.id LIMIT 1"#,
                name,
                media
            )
            .fetch_optional(&mut *c)
            .await?
        }
    };
    let id = match found {
        Some(id) => id,
        None => {
            sqlx::query_scalar!(
                "INSERT INTO collections (name) VALUES ($1) RETURNING id",
                name
            )
            .fetch_one(&mut *c)
            .await?
        }
    };
    for (ns, value) in ids {
        sqlx::query!(
            r#"INSERT INTO collection_external_ids ("collectionId", provider, value) VALUES ($1, $2, $3)
               ON CONFLICT DO NOTHING"#,
            id,
            ns,
            value
        )
        .execute(&mut *c)
        .await?;
    }
    Ok(id)
}

/// `enter` for a provider: a position is never replaced by none, and a listed collection keeps the one it has.
async fn enter_merged(
    c: &mut PgConnection,
    media: i32,
    collection: i32,
    at: At,
    listed: bool,
) -> sqlx::Result<()> {
    sqlx::query(
        r#"INSERT INTO collection_entries ("collectionId", "mediaId", position, "positionLabel")
           VALUES ($1, $2, $3::text::numeric, $4)
           ON CONFLICT ON CONSTRAINT "UQ_collection_entries" DO UPDATE SET
             position = CASE WHEN $5 OR EXCLUDED.position IS NULL AND EXCLUDED."positionLabel" IS NULL
                             THEN COALESCE(collection_entries.position, EXCLUDED.position)
                             ELSE EXCLUDED.position END,
             "positionLabel" = CASE WHEN $5 OR EXCLUDED.position IS NULL AND EXCLUDED."positionLabel" IS NULL
                             THEN COALESCE(collection_entries."positionLabel", EXCLUDED."positionLabel")
                             ELSE EXCLUDED."positionLabel" END,
             "positionEnd" = CASE WHEN $5 THEN collection_entries."positionEnd" ELSE NULL END"#,
    )
    .bind(collection)
    .bind(media)
    .bind(at.0)
    .bind(at.1)
    .bind(listed)
    .execute(c)
    .await?;
    Ok(())
}

/// Writes the media's work-level entry of a collection, as a hand edit.
async fn enter(c: &mut PgConnection, media: i32, collection: i32, at: At) -> sqlx::Result<()> {
    sqlx::query!(
        r#"INSERT INTO collection_entries ("collectionId", "mediaId", position, "positionLabel")
           VALUES ($1, $2, $3::text::numeric, $4)
           ON CONFLICT ON CONSTRAINT "UQ_collection_entries" DO UPDATE
           SET position = EXCLUDED.position, "positionLabel" = EXCLUDED."positionLabel",
                        "positionEnd" = NULL"#,
        collection,
        media,
        at.0,
        at.1
    )
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Takes the media out of every work-level collection but `keep`, deleting a collection left empty.
async fn leave_others(c: &mut PgConnection, media: i32, keep: &[i32]) -> sqlx::Result<()> {
    sqlx::query!(
        r#"WITH left_ AS (
             DELETE FROM collection_entries
              WHERE "mediaId" = $1 AND "itemId" IS NULL AND NOT ("collectionId" = ANY($2))
              RETURNING "collectionId")
           DELETE FROM collections c WHERE c.id IN (SELECT "collectionId" FROM left_)
             AND NOT EXISTS (SELECT 1 FROM collection_entries e
                              WHERE e."collectionId" = c.id AND e."mediaId" <> $1)
             AND NOT EXISTS (SELECT 1 FROM series_watches w WHERE w."collectionId" = c.id)"#,
        media,
        keep
    )
    .execute(&mut *c)
    .await?;
    Ok(())
}

async fn locked(c: &mut PgConnection, media: i32) -> sqlx::Result<bool> {
    Ok(field_sources::locked_fields(&mut *c, media)
        .await?
        .contains(&Field::Collection))
}

/// The provider path of a video (import, refresh): the media is in the collections of `entries` and
/// out of every other, an empty list clearing them; an id match renames, a nameless entry joins with
/// `''` and an entry with no id is dropped. A hand-locked `collection` is left alone.
pub async fn provider_video(
    c: &mut PgConnection,
    media: i32,
    entries: &[Entry],
) -> sqlx::Result<()> {
    orphans::hold(c).await?;
    if locked(c, media).await? {
        return Ok(());
    }
    let entries: Vec<&Entry> = entries.iter().filter(|e| !e.ids.is_empty()).collect();
    lock_ids(c, media, entries.iter().flat_map(|e| &e.ids)).await?;
    let mut keep = vec![];
    for e in &entries {
        let id = find_or_create(c, media, &e.name, &e.ids).await?;
        sqlx::query!(
            "UPDATE collections SET name = $2 WHERE id = $1 AND $2 <> '' AND name IS DISTINCT FROM $2",
            id,
            e.name
        )
        .execute(&mut *c)
        .await?;
        keep.push(id);
    }
    gone(lock_rows(c, media, &keep).await?)?;
    for (e, id) in entries.iter().zip(&keep) {
        enter_merged(c, media, *id, e.at.clone(), false).await?;
    }
    leave_others(c, media, &keep).await
}

/// The collections the media is in that hold an id of a series namespace: they are listed by a plugin.
async fn listed(st: &AppState, c: &mut PgConnection, media: i32) -> sqlx::Result<Vec<i32>> {
    let entered: Vec<i32> = sqlx::query_scalar(
        r#"SELECT "collectionId" FROM collection_entries WHERE "mediaId" = $1 AND "itemId" IS NULL"#,
    )
    .bind(media)
    .fetch_all(&mut *c)
    .await?;
    let mut out: Vec<i32> = series_ids(st, c, &entered)
        .await?
        .into_iter()
        .map(|(id, ..)| id)
        .collect();
    out.dedup();
    Ok(out)
}

/// The provider path of a book (attach), run under the `books:link` lock: puts the media in the
/// collections of the merged `collection` entries and out of any other; an empty list changes nothing.
/// A collection a plugin lists keeps the media and its position, and answers to its own ids only.
pub(crate) async fn provider_book(
    st: &AppState,
    c: &mut PgConnection,
    media: i32,
    merged: &Map<String, Value>,
    provider: Option<Namespace>,
    seen: &[SeenId],
) -> sqlx::Result<()> {
    if locked(c, media).await? {
        return Ok(());
    }
    let entries: Vec<Entry> = Entry::of_record(merged)
        .into_iter()
        .filter(|e| !e.name.is_empty())
        .collect();
    if entries.is_empty() {
        return Ok(());
    }
    let legacy = |e: &Entry| match (provider, e.bare_id.as_deref()) {
        (Some(Namespace::AUDIBLE), Some(i)) => {
            ExternalProvider::Asin.normalize(i).map(|v| ("asin", v))
        }
        (Some(Namespace::BNF), Some(i)) => ExternalProvider::Bnf.normalize(i).map(|v| ("bnf", v)),
        _ => None,
    };
    let mut exts: Vec<Vec<(String, String)>> = vec![];
    for e in &entries {
        let mut ids = e.ids.clone();
        ids.extend(legacy(e).map(|(p, v)| (p.to_owned(), v)));
        for s in seen.iter().filter(|s| same_name(&s.name, &e.name)) {
            if !ids.iter().any(|(n, i)| *n == s.ns && *i == s.id) {
                ids.push((s.ns.clone(), s.id.clone()));
            }
        }
        exts.push(ids);
    }
    lock_ids(c, media, exts.iter().flatten()).await?;
    let pinned = listed(st, c, media).await?;
    let mut keep = pinned.clone();
    let mut writes: Vec<(i32, At)> = vec![];
    let mut made: Vec<(&str, i32)> = vec![];
    for (e, ids) in entries.iter().zip(&exts) {
        if ids.is_empty() && made.iter().any(|(n, _)| same_name(n, &e.name)) {
            continue;
        }
        let known = by_ids(c, ids).await?;
        let foreign =
            known.is_some_and(|k| !pinned.contains(&k)) || (known.is_none() && !e.ids.is_empty());
        if !pinned.is_empty() && foreign {
            continue;
        }
        let id = find_or_create(c, media, &e.name, ids).await?;
        made.push((&e.name, id));
        writes.push((id, e.at.clone()));
        keep.push(id);
    }
    if keep.is_empty() {
        return Ok(());
    }
    gone(lock_rows(c, media, &keep).await?)?;
    for (id, at) in writes {
        enter_merged(c, media, id, at, pinned.contains(&id)).await?;
    }
    leave_others(c, media, &keep).await
}

/// The collection a hand edit names: an existing one by id, or one by name.
pub(crate) enum Pick<'a> {
    Id(i32),
    Name(&'a str),
}

/// Puts the media in one collection at `position` (`None`: in none), as a hand edit. A name keeps
/// the media's current collection of that `name_key`, so a re-save never swaps it. False when the
/// collection of a `Pick::Id` is gone.
pub(crate) async fn hand(
    c: &mut PgConnection,
    media: i32,
    entry: Option<(Pick<'_>, Option<&str>)>,
) -> sqlx::Result<bool> {
    let mut named_ids = vec![];
    if let Some((Pick::Id(id), _)) = &entry {
        named_ids = sqlx::query_as::<_, (String, String)>(
            r#"SELECT provider, value FROM collection_external_ids WHERE "collectionId" = $1"#,
        )
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
    }
    lock_ids(c, media, named_ids.iter()).await?;
    let mut keep = vec![];
    let mut write = None;
    if let Some((pick, at)) = entry {
        let id = match pick {
            Pick::Id(id) => id,
            Pick::Name(name) => {
                let current = sqlx::query_scalar!(
                    r#"SELECT c.id FROM collection_entries e JOIN collections c ON c.id = e."collectionId"
                       WHERE e."mediaId" = $1 AND e."itemId" IS NULL AND name_key(c.name) = name_key($2)
                       ORDER BY c.id LIMIT 1"#,
                    media,
                    name
                )
                .fetch_optional(&mut *c)
                .await?;
                match current {
                    Some(id) => id,
                    None => find_or_create(c, media, name, &[]).await?,
                }
            }
        };
        write = Some((id, at.map_or((None, None), position)));
        keep.push(id);
    }
    if !lock_rows(c, media, &keep).await? {
        return Ok(false);
    }
    if let Some((id, at)) = write {
        enter(c, media, id, at).await?;
    }
    leave_others(c, media, &keep).await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::PgPool;

    fn tmdb(value: &str, name: &str) -> Entry {
        Entry {
            name: name.to_owned(),
            ids: vec![("tmdb".into(), value.to_owned())],
            ..Entry::default()
        }
    }

    async fn movie(db: &PgPool, title: &str) -> i32 {
        sqlx::query_scalar(r#"INSERT INTO media (title, type) VALUES ($1, 'movie') RETURNING id"#)
            .bind(title)
            .fetch_one(db)
            .await
            .unwrap()
    }

    async fn write(db: &PgPool, media: i32, entries: Vec<Entry>) {
        let mut tx = db.begin().await.unwrap();
        provider_video(&mut tx, media, &entries).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn membership(db: &PgPool) -> Vec<(i32, String, String)> {
        sqlx::query_as(
            r#"SELECT e."mediaId", c.name, x.value FROM collection_entries e
               JOIN collections c ON c.id = e."collectionId"
               JOIN collection_external_ids x ON x."collectionId" = c.id
               WHERE e."itemId" IS NULL ORDER BY 1"#,
        )
        .fetch_all(db)
        .await
        .unwrap()
    }

    async fn collection_count(db: &PgPool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM collections")
            .fetch_one(db)
            .await
            .unwrap()
    }

    #[sqlx::test(migrations = false)]
    async fn a_collection_is_found_renamed_left_and_collected(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let (a, b) = (movie(&db, "a").await, movie(&db, "b").await);
        write(&db, a, vec![tmdb("7", "One")]).await;
        write(&db, b, vec![tmdb("7", "Renamed")]).await;
        let want = |name: &str| {
            vec![
                (a, name.to_owned(), "7".to_owned()),
                (b, name.to_owned(), "7".to_owned()),
            ]
        };
        assert_eq!(
            membership(&db).await,
            want("Renamed"),
            "one collection, named by the last write"
        );
        assert_eq!(collection_count(&db).await, 1);

        write(&db, a, vec![tmdb("8", "Other")]).await;
        assert_eq!(
            membership(&db).await,
            [
                (a, "Other".to_owned(), "8".to_owned()),
                (b, "Renamed".to_owned(), "7".to_owned())
            ]
        );
        write(&db, b, vec![]).await;
        assert_eq!(
            membership(&db).await,
            [(a, "Other".to_owned(), "8".to_owned())],
            "a collection left empty is deleted"
        );
        assert_eq!(collection_count(&db).await, 1);
        write(&db, a, vec![]).await;
        assert_eq!(collection_count(&db).await, 0);
    }

    #[sqlx::test(migrations = false)]
    async fn a_nameless_write_keeps_the_stored_name(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let (a, b) = (movie(&db, "a").await, movie(&db, "b").await);
        write(&db, a, vec![tmdb("7", "One")]).await;
        write(&db, b, vec![tmdb("7", "")]).await;
        assert_eq!(membership(&db).await[1].1, "One");
    }

    #[sqlx::test(migrations = false)]
    async fn an_entry_with_no_id_is_dropped(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let a = movie(&db, "a").await;
        let nameless_id = Entry {
            name: "Lone".into(),
            ..Entry::default()
        };
        write(&db, a, vec![nameless_id]).await;
        assert_eq!(collection_count(&db).await, 0);
    }

    #[sqlx::test(migrations = false)]
    async fn one_writer_leaving_and_one_joining_keep_the_collection(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let (a, b) = (movie(&db, "a").await, movie(&db, "b").await);
        for _ in 0..20 {
            write(&db, a, vec![tmdb("7", "One")]).await;
            write(&db, b, vec![]).await;
            tokio::join!(
                write(&db, a, vec![tmdb("8", "Other")]),
                write(&db, b, vec![tmdb("7", "One")])
            );
            let want = [
                (a, "Other".to_owned(), "8".to_owned()),
                (b, "One".to_owned(), "7".to_owned()),
            ];
            assert_eq!(membership(&db).await, want);
            write(&db, a, vec![]).await;
            write(&db, b, vec![]).await;
        }
    }

    #[sqlx::test(migrations = false)]
    async fn two_writers_of_one_new_collection_make_one(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let (a, b) = (movie(&db, "a").await, movie(&db, "b").await);
        tokio::join!(
            write(&db, a, vec![tmdb("9", "Same")]),
            write(&db, b, vec![tmdb("9", "Same")])
        );
        assert_eq!(collection_count(&db).await, 1);
        assert_eq!(membership(&db).await.len(), 2);
    }

    #[sqlx::test(migrations = false)]
    async fn a_hand_join_and_a_refresh_leaving_the_collection_never_dangle(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let (a, b) = (movie(&db, "a").await, movie(&db, "b").await);
        for _ in 0..20 {
            write(&db, a, vec![tmdb("7", "One")]).await;
            let target: i32 = sqlx::query_scalar("SELECT id FROM collections")
                .fetch_one(&db)
                .await
                .unwrap();
            let join = async {
                let mut tx = db.begin().await.unwrap();
                let joined = hand(&mut tx, b, Some((Pick::Id(target), None)))
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
                joined
            };
            let (_, joined) = tokio::join!(write(&db, a, vec![tmdb("8", "Other")]), join);
            let in_target: Vec<i32> = sqlx::query_scalar(
                r#"SELECT "mediaId" FROM collection_entries WHERE "collectionId" = $1"#,
            )
            .bind(target)
            .fetch_all(&db)
            .await
            .unwrap();
            if joined {
                assert_eq!(in_target, [b], "the hand join kept the collection alive");
            } else {
                assert!(in_target.is_empty(), "the collection went before the join");
                assert_eq!(collection_count(&db).await, 1);
            }
            write(&db, a, vec![]).await;
            let mut tx = db.begin().await.unwrap();
            hand(&mut tx, b, None).await.unwrap();
            tx.commit().await.unwrap();
            assert_eq!(collection_count(&db).await, 0);
        }
    }

    #[sqlx::test(migrations = false)]
    async fn a_hand_edit_by_name_keeps_the_current_collection_and_creates_otherwise(db: PgPool) {
        crate::db::migrate(&db).await.unwrap();
        let a = movie(&db, "a").await;
        let mut c = db.acquire().await.unwrap();
        assert!(
            hand(&mut c, a, Some((Pick::Name("Saga"), Some("2"))))
                .await
                .unwrap()
        );
        assert!(
            hand(&mut c, a, Some((Pick::Name("SAGA"), Some("3"))))
                .await
                .unwrap()
        );
        assert_eq!(collection_count(&db).await, 1, "a re-save never swaps");
        let at: Option<String> =
            sqlx::query_scalar("SELECT position::text FROM collection_entries")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(at.as_deref(), Some("3"));
        assert!(hand(&mut c, a, None).await.unwrap());
        assert_eq!(collection_count(&db).await, 0);
        assert!(
            !hand(&mut c, a, Some((Pick::Id(404), None))).await.unwrap(),
            "an unknown collection joins nothing"
        );
    }
}
