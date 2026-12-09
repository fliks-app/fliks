//! `attach` and `identify` against fake providers registered in the metadata registry.
use super::{
    ANCHOR,
    identify::{BookHints, BookMatch, identify},
    link::{attach, attach_with, stored},
};
use crate::sync::MutexExt;
use crate::{
    config::Config,
    metadata::{
        EditionRef, MetaError, MetadataProvider, PersonDetails, Search, Upstream, provider::Call,
    },
    state::AppState,
};
use fliks_domain::{
    external_id::Namespace,
    media::{family::Family, kind::MediaKind},
    metadata::{
        language::Resolved,
        limiter::{Limits, Priority},
    },
};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

pub(crate) const SECRET: &str = "0123456789abcdef0123456789abcdef";
pub(crate) const ISBN: &str = "9780306406157";
const P: Priority = Priority::Interactive;

#[derive(Default)]
pub(crate) struct Fake {
    id: Option<Namespace>,
    pub(crate) works: HashMap<String, Value>,
    pub(crate) children: HashMap<String, Vec<Value>>,
    editions: HashMap<(Namespace, String), Value>,
    finds: HashMap<(Namespace, String), String>,
    pub(crate) found: Vec<Value>,
    pub(crate) broken: bool,
    /// The kinds served besides books, none by default.
    kinds: Vec<MediaKind>,
    pub(crate) delay: std::time::Duration,
    /// `seriesNamespaces` and the listing each series id answers.
    pub(crate) series_ns: Vec<String>,
    pub(crate) listings: HashMap<String, Value>,
    pub(crate) ttl: std::time::Duration,
    pub(crate) calls: Arc<Mutex<Vec<String>>>,
    /// The status `find_by` fails with.
    pub(crate) find_fails: Option<u16>,
    /// Works answering a statusless upstream error that is no outage (a record the plugin cannot parse).
    pub(crate) invalid: Vec<String>,
}

impl Fake {
    pub(crate) fn new(id: Namespace) -> Self {
        Self {
            id: Some(id),
            ..Self::default()
        }
    }

    /// Serves `kinds` instead of books.
    pub(crate) fn serving(mut self, kinds: &[MediaKind]) -> Self {
        self.kinds = kinds.to_vec();
        self
    }

    pub(crate) fn edition(mut self, ns: Namespace, v: &str, record: Value) -> Self {
        self.editions.insert((ns, v.into()), record);
        self
    }

    pub(crate) fn find(mut self, ns: Namespace, v: &str, work: &str) -> Self {
        self.finds.insert((ns, v.into()), work.into());
        self
    }

    fn log(&self, what: &str) {
        self.calls.lock_clean().push(what.into());
    }
}

fn down<T: Send + 'static>() -> Call<'static, T> {
    Box::pin(async { Err(Upstream::new(Some(500), "down")) })
}

impl MetadataProvider for Fake {
    fn id(&self) -> Namespace {
        self.id.unwrap()
    }
    fn supports(&self, kind: MediaKind) -> bool {
        match self.kinds.as_slice() {
            [] => kind == MediaKind::Book,
            k => k.contains(&kind),
        }
    }
    fn has_persons(&self) -> bool {
        false
    }
    fn limits(&self) -> Limits {
        Limits::new(100.0, 100)
    }
    fn series_namespaces(&self) -> &[String] {
        &self.series_ns
    }
    fn snapshot_ttl(&self, _: &str) -> Option<std::time::Duration> {
        Some(self.ttl)
    }
    fn has_lists(&self, _: MediaKind) -> bool {
        !self.listings.is_empty()
    }
    fn list<'a>(
        &'a self,
        _: MediaKind,
        _: &'a str,
        params: &'a [(String, String)],
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Value> {
        self.log("list");
        let id = params
            .iter()
            .find(|(k, _)| k == "id")
            .map(|(_, v)| v.as_str());
        let r = id.and_then(|i| self.listings.get(i)).cloned();
        Box::pin(async move { r.ok_or_else(|| Upstream::new(Some(404), "no series")) })
    }
    fn search<'a>(
        &'a self,
        _: &'a Search<'a>,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Vec<Value>> {
        self.log("search");
        if self.broken {
            return down();
        }
        let r = self.found.clone();
        Box::pin(async move { Ok(r) })
    }
    fn fetch_work<'a>(
        &'a self,
        _: MediaKind,
        id: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Value> {
        self.log("work");
        if self.broken {
            return down();
        }
        let r = self.works.get(id).cloned();
        let delay = self.delay;
        let invalid = self.invalid.iter().any(|w| w == id);
        Box::pin(async move {
            tokio::time::sleep(delay).await;
            if invalid {
                return Err(Upstream::new(None, "no title"));
            }
            r.ok_or_else(|| Upstream::new(Some(404), "no work"))
        })
    }
    fn fetch_children<'a>(
        &'a self,
        _: MediaKind,
        id: &'a str,
        _: Option<u32>,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Vec<Value>> {
        let r = self.children.get(id).cloned().unwrap_or_default();
        Box::pin(async move { Ok(r) })
    }
    fn child_stubs<'a>(
        &'a self,
        _: MediaKind,
        _: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Vec<Value>> {
        Box::pin(async { Ok(vec![]) })
    }
    fn find_by<'a>(
        &'a self,
        s: Namespace,
        id: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Option<(String, MediaKind)>> {
        self.log("find_by");
        if let Some(status) = self.find_fails {
            return Box::pin(async move { Err(Upstream::new(Some(status), "refused")) });
        }
        let r = self.finds.get(&(s, id.to_owned())).map(|w| {
            (
                w.clone(),
                self.kinds.first().copied().unwrap_or(MediaKind::Book),
            )
        });
        Box::pin(async move { Ok(r) })
    }
    fn fetch_person<'a>(
        &'a self,
        _: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, PersonDetails> {
        down()
    }
    fn person_credits<'a>(
        &'a self,
        _: &'a str,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, crate::metadata::Credits> {
        down()
    }
    fn fetch_edition<'a>(
        &'a self,
        e: &'a EditionRef<'a>,
        _: &'a Resolved,
        _: Priority,
    ) -> Call<'a, Option<Value>> {
        self.log("edition");
        if self.broken {
            return down();
        }
        let r = self
            .editions
            .get(&(e.namespace, e.value.to_owned()))
            .cloned();
        Box::pin(async move { Ok(r) })
    }
}

pub(crate) fn state(db: &PgPool, fakes: Vec<Fake>) -> AppState {
    let st = AppState::new(db.clone(), Config::from_lookup(|_| None), SECRET);
    for f in fakes {
        st.metadata.add_plugin(Arc::new(f));
    }
    st
}

pub(crate) fn anchor() -> Fake {
    let mut f = Fake::new(Namespace::OPENLIBRARY);
    f.works.insert(
        "OL1W".into(),
        json!({"title": "Alpha", "overview": "OL text", "year": 1999, "subjects": ["Novel"],
               "authors": [{"name": "Una Roe", "id": "OL7A"}],
               "series": [{"name": "Cycle", "position": "2", "id": null}]}),
    );
    f
}

fn text_edition_records() -> (Fake, Fake) {
    let ol = anchor().edition(
        Namespace::ISBN,
        ISBN,
        json!({"externalId": "OL5M", "title": "Alpha", "publisher": "Pub", "pageCount": 320,
               "language": "fre", "releaseDate": "2001-05", "isbn13": [ISBN]}),
    );
    let gb = Fake::new(Namespace::GOOGLEBOOKS).edition(
        Namespace::ISBN,
        ISBN,
        json!({"externalId": "gb1", "overview": "Long text", "subtitle": "A subtitle"}),
    );
    (ol, gb)
}

async fn book(db: &PgPool) -> i32 {
    sqlx::query_scalar(
        r#"INSERT INTO media (title, type) VALUES ('Untitled', 'book') RETURNING id"#,
    )
    .fetch_one(db)
    .await
    .unwrap()
}

async fn edition(db: &PgPool, media: i32, family: &str) -> i32 {
    sqlx::query_scalar(r#"INSERT INTO editions ("mediaId", family) VALUES ($1, $2) RETURNING id"#)
        .bind(media)
        .bind(family)
        .fetch_one(db)
        .await
        .unwrap()
}

fn matched(edition: &[(Namespace, &str)]) -> BookMatch {
    BookMatch {
        work: "OL1W".into(),
        edition: edition.iter().map(|(p, v)| (*p, (*v).to_owned())).collect(),
        confidence: 100,
    }
}

async fn strings(db: &PgPool, sql: &'static str, id: i32) -> Vec<String> {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_text_edition_is_linked_merged_and_written(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let (ol, gb) = text_edition_records();
    let st = state(&db, vec![ol, gb]);
    let media = book(&db).await;
    let ed = edition(&db, media, "text").await;
    attach(
        &st,
        media,
        Some(ed),
        &matched(&[(Namespace::ISBN, ISBN)]),
        P,
    )
    .await
    .unwrap();

    let row: (String, Option<String>, Option<i32>) =
        sqlx::query_as(r#"SELECT title, overview, year FROM media WHERE id = $1"#)
            .bind(media)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(row, ("Alpha".into(), Some("Long text".into()), Some(1999)));
    let sub: Option<String> =
        sqlx::query_scalar(r#"SELECT subtitle FROM book_details WHERE "mediaId" = $1"#)
            .bind(media)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(sub.as_deref(), Some("A subtitle"));
    assert_eq!(
        strings(&db, r#"SELECT value FROM media_external_ids WHERE "mediaId" = $1 AND provider = 'openlibrary'"#, media).await,
        ["OL1W"]
    );
    assert_eq!(
        strings(&db, r#"SELECT provider || ':' || value FROM edition_external_ids WHERE "editionId" = $1 ORDER BY 1"#, ed).await,
        ["googlebooks:gb1".to_owned(), format!("isbn:{ISBN}"), "openlibrary:OL5M".to_owned()]
    );
    let facts: (Option<String>, Option<i32>, Option<String>, Option<String>) = sqlx::query_as(
        r#"SELECT publisher, "pageCount", language, title FROM editions WHERE id = $1"#,
    )
    .bind(ed)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        facts,
        (Some("Pub".into()), Some(320), Some("fr".into()), None)
    );
    assert_eq!(
        strings(
            &db,
            r#"SELECT date::text FROM media_release_dates WHERE "editionId" = $1"#,
            ed
        )
        .await,
        ["2001-05-01"]
    );
    assert_eq!(
        strings(&db, r#"SELECT p.name || '|' || p."sortName" FROM media_credits c JOIN persons p ON p.id = c."personId"
                        WHERE c."mediaId" = $1 AND c.role = 'author' AND c."editionId" IS NULL"#, media).await,
        ["Una Roe|Roe, Una"]
    );
    assert_eq!(
        strings(&db, r#"SELECT x.value FROM person_external_ids x JOIN media_credits c ON c."personId" = x."personId" WHERE c."mediaId" = $1"#, media).await,
        ["OL7A"]
    );
    assert_eq!(
        strings(&db, r#"SELECT c.name || '|' || e.position::text FROM collection_entries e JOIN collections c ON c.id = e."collectionId" WHERE e."mediaId" = $1"#, media).await,
        ["Cycle|2"]
    );
    assert_eq!(
        strings(&db, r#"SELECT field || ':' || provider FROM media_field_sources WHERE "mediaId" = $1 AND field IN ('title', 'overview', 'subtitle') ORDER BY 1"#, media).await,
        ["overview:googlebooks", "subtitle:googlebooks", "title:openlibrary"]
    );
    assert_eq!(
        strings(&db, r#"SELECT field || ':' || provider FROM edition_field_sources WHERE "editionId" = $1 AND field IN ('publisher', 'language') ORDER BY 1"#, ed).await,
        ["language:openlibrary", "publisher:openlibrary"]
    );
    assert_eq!(
        stored(&db, media, Some(ed))
            .await
            .unwrap()
            .map(|m| (m.work, m.edition.len())),
        Some(("OL1W".into(), 3))
    );
}

#[sqlx::test(migrations = false)]
async fn attaching_twice_changes_nothing_more(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let (ol, gb) = text_edition_records();
    let st = state(&db, vec![ol, gb]);
    let media = book(&db).await;
    let ed = edition(&db, media, "text").await;
    let m = matched(&[(Namespace::ISBN, ISBN)]);
    attach(&st, media, Some(ed), &m, P).await.unwrap();
    attach(&st, media, Some(ed), &m, P).await.unwrap();
    for (sql, id, n) in [
        (
            r#"SELECT count(*)::text FROM media_credits WHERE "mediaId" = $1"#,
            media,
            "1",
        ),
        (
            r#"SELECT count(*)::text FROM collection_entries WHERE "mediaId" = $1"#,
            media,
            "1",
        ),
        (
            r#"SELECT count(*)::text FROM edition_external_ids WHERE "editionId" = $1"#,
            ed,
            "3",
        ),
        (r#"SELECT count(*)::text FROM collections"#, media, "1"),
    ] {
        assert_eq!(strings(&db, sql, id).await, [n], "{sql}");
    }
}

#[sqlx::test(migrations = false)]
async fn an_audio_edition_takes_its_series_and_the_file_narrator(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let audible = Fake::new(Namespace::AUDIBLE).edition(
        Namespace::ASIN,
        "B000000002",
        json!({"externalId": "B000000002", "asin": "B000000002", "format": "audio", "durationSeconds": 3600,
               "language": "fr", "narrators": [{"name": "Voice B", "id": "B000000003"}],
               "series": [{"name": "Cycle A", "position": "2", "id": "B000000001"}]}),
    );
    let st = state(&db, vec![anchor(), audible]);
    let media = book(&db).await;
    let ed = edition(&db, media, "audio").await;
    let file = json!({"narrators": [{"name": "Voice A", "id": null}]});
    let file: &Map<String, Value> = file.as_object().unwrap();
    attach_with(
        &st,
        media,
        Some(ed),
        Some(&matched(&[(Namespace::ASIN, "B000000002")])),
        Some(file),
        P,
    )
    .await
    .unwrap();
    assert_eq!(
        strings(&db, r#"SELECT p.name FROM media_credits c JOIN persons p ON p.id = c."personId" WHERE c."editionId" = $1 AND c.role = 'narrator'"#, ed).await,
        ["Voice A"]
    );
    assert_eq!(
        strings(&db, r#"SELECT c.name || '|' || x.value FROM collection_entries e JOIN collections c ON c.id = e."collectionId"
                        JOIN collection_external_ids x ON x."collectionId" = c.id WHERE e."mediaId" = $1"#, media).await,
        ["Cycle A|B000000001"]
    );
    assert_eq!(
        strings(&db, r#"SELECT count(*)::text FROM collections"#, 0).await,
        ["1"]
    );
    let facts: (Option<String>, Option<i32>) =
        sqlx::query_as(r#"SELECT format, "durationSeconds" FROM editions WHERE id = $1"#)
            .bind(ed)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(facts, (Some("audio".into()), Some(3600)));
    assert_eq!(
        strings(&db, r#"SELECT provider FROM edition_field_sources WHERE "editionId" = $1 AND field = 'narrators'"#, ed).await,
        ["file"]
    );
}

#[sqlx::test(migrations = false)]
async fn an_asin_is_stored_on_an_edition_only(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let audible = Fake::new(Namespace::AUDIBLE).edition(
        Namespace::ASIN,
        "B000000002",
        json!({"title": "Alpha (audio)"}),
    );
    let st = state(&db, vec![anchor(), audible]);
    let media = book(&db).await;
    attach(
        &st,
        media,
        None,
        &matched(&[(Namespace::ASIN, "B000000002")]),
        P,
    )
    .await
    .unwrap();
    assert_eq!(
        strings(
            &db,
            "SELECT count(*)::text FROM edition_external_ids WHERE $1 > 0",
            1
        )
        .await,
        ["0"]
    );
}

#[sqlx::test(migrations = false)]
async fn locked_fields_and_failing_providers_do_not_stop_the_attach(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let (ol, mut gb) = text_edition_records();
    gb.broken = true;
    let st = state(&db, vec![ol, gb]);
    let media = book(&db).await;
    let ed = edition(&db, media, "text").await;
    sqlx::query(r#"UPDATE media SET overview = 'mine' WHERE id = $1"#)
        .bind(media)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO media_field_sources ("mediaId", field, provider, locked) VALUES ($1, 'overview', NULL, true)"#)
        .bind(media).execute(&db).await.unwrap();
    sqlx::query(r#"UPDATE editions SET publisher = 'Mine' WHERE id = $1"#)
        .bind(ed)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO edition_field_sources ("editionId", field, provider, locked) VALUES ($1, 'publisher', NULL, true)"#)
        .bind(ed).execute(&db).await.unwrap();
    attach(
        &st,
        media,
        Some(ed),
        &matched(&[(Namespace::ISBN, ISBN)]),
        P,
    )
    .await
    .unwrap();
    assert_eq!(
        strings(&db, "SELECT overview FROM media WHERE id = $1", media).await,
        ["mine"]
    );
    assert_eq!(
        strings(&db, "SELECT publisher FROM editions WHERE id = $1", ed).await,
        ["Mine"]
    );
    assert_eq!(
        strings(&db, "SELECT title FROM media WHERE id = $1", media).await,
        ["Alpha"]
    );
    assert_eq!(
        strings(&db, r#"SELECT locked::text FROM media_field_sources WHERE "mediaId" = $1 AND field = 'overview'"#, media).await,
        ["true"]
    );
}

#[sqlx::test(migrations = false)]
async fn a_work_held_by_another_media_is_left_unlinked_and_unwritten(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let st = state(&db, vec![anchor()]);
    let (other, media) = (book(&db).await, book(&db).await);
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', 'openlibrary', 'OL1W')"#)
        .bind(other).execute(&db).await.unwrap();
    attach(&st, media, None, &matched(&[]), P).await.unwrap();
    assert!(
        strings(
            &db,
            r#"SELECT value FROM media_external_ids WHERE "mediaId" = $1"#,
            media
        )
        .await
        .is_empty()
    );
    assert_eq!(
        strings(&db, "SELECT title FROM media WHERE id = $1", media).await,
        ["Untitled"]
    );
}

async fn library(db: &PgPool, id: i32) {
    sqlx::query("INSERT INTO libraries (id, name) VALUES ($1, 'L' || $1::text)")
        .bind(id)
        .execute(db)
        .await
        .unwrap();
}

async fn holder_in(db: &PgPool, library_id: i32) -> i32 {
    let m: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId") VALUES ('Held', 'book', $1) RETURNING id"#,
    )
    .bind(library_id)
    .fetch_one(db)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', 'openlibrary', 'OL1W')"#)
        .bind(m)
        .execute(db)
        .await
        .unwrap();
    m
}

async fn book_in(db: &PgPool, library_id: i32) -> (i32, i32) {
    let m: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type, "libraryId") VALUES ('Dup', 'book', $1) RETURNING id"#,
    )
    .bind(library_id)
    .fetch_one(db)
    .await
    .unwrap();
    (m, edition(db, m, "text").await)
}

#[sqlx::test(migrations = false)]
async fn a_duplicate_in_another_library_is_not_absorbed(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let st = state(&db, vec![anchor()]);
    library(&db, 1).await;
    library(&db, 2).await;
    let held = holder_in(&db, 1).await;
    let (dup, ed) = book_in(&db, 2).await;
    attach(&st, dup, Some(ed), &matched(&[]), P).await.unwrap();
    let owner: i32 = sqlx::query_scalar(r#"SELECT "mediaId" FROM editions WHERE id = $1"#)
        .bind(ed)
        .fetch_one(&db)
        .await
        .unwrap();
    let alive: i64 = sqlx::query_scalar("SELECT count(*) FROM media WHERE id = ANY($1)")
        .bind([held, dup])
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!((owner, alive), (dup, 2));
}

#[sqlx::test(migrations = false)]
async fn a_duplicate_in_the_same_library_is_absorbed(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let st = state(&db, vec![anchor()]);
    library(&db, 1).await;
    let held = holder_in(&db, 1).await;
    let (dup, ed) = book_in(&db, 1).await;
    attach(&st, dup, Some(ed), &matched(&[]), P).await.unwrap();
    let owner: i32 = sqlx::query_scalar(r#"SELECT "mediaId" FROM editions WHERE id = $1"#)
        .bind(ed)
        .fetch_one(&db)
        .await
        .unwrap();
    let gone: i64 = sqlx::query_scalar("SELECT count(*) FROM media WHERE id = $1")
        .bind(dup)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!((owner, gone), (held, 0));
}

fn hints() -> BookHints {
    BookHints {
        family: Family::Text,
        isbns: vec![],
        asin: None,
        title: Some("Alpha".into()),
        authors: vec!["Una Roe".into()],
        narrators: vec![],
        language: None,
        series: None,
        year: None,
    }
}

fn search_hit(title: &str, author: &str, work: &str) -> Value {
    json!({"externalId": work, "title": title, "authors": [{"name": author, "id": null}], "year": 1999})
}

#[sqlx::test(migrations = false)]
async fn identify_by_isbn_then_by_a_search_above_the_threshold(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let mut ol = anchor();
    ol.finds
        .insert((Namespace::ISBN, ISBN.into()), "OL1W".into());
    ol.found = vec![
        search_hit("Alpha Two", "Una Roe", "OL2W"),
        search_hit("Alpha", "Una Roe", "OL1W"),
    ];
    let st = state(&db, vec![ol]);

    let strong = BookHints {
        isbns: vec!["978-0-306-40615-7".into()],
        title: None,
        authors: vec![],
        ..hints()
    };
    let m = identify(&st, &strong, P).await.unwrap().unwrap();
    assert_eq!(
        (m.work.as_str(), m.confidence, m.edition),
        ("OL1W", 100, vec![(Namespace::ISBN, ISBN.to_owned())])
    );

    let m = identify(&st, &hints(), P).await.unwrap().unwrap();
    assert_eq!(m.work, "OL1W");
    assert!(m.confidence >= 85 && m.edition.is_empty());

    let other = BookHints {
        authors: vec!["John Doe".into()],
        ..hints()
    };
    assert!(identify(&st, &other, P).await.unwrap().is_none());
    let bare = BookHints {
        authors: vec![],
        ..hints()
    };
    assert!(identify(&st, &bare, P).await.unwrap().is_none());
}

#[sqlx::test(migrations = false)]
async fn identify_reads_the_title_of_an_asin_and_needs_the_anchor(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let mut ol = anchor();
    ol.found = vec![search_hit("Alpha", "Una Roe", "OL1W")];
    let audible = Fake::new(Namespace::AUDIBLE).edition(
        Namespace::ASIN,
        "B000000002",
        json!({"title": "Alpha", "authors": [{"name": "Una Roe", "id": null}]}),
    );
    let st = state(&db, vec![ol, audible]);
    let h = BookHints {
        family: Family::Audio,
        asin: Some("B000000002".into()),
        title: None,
        authors: vec![],
        ..hints()
    };
    let m = identify(&st, &h, P).await.unwrap().unwrap();
    assert_eq!(
        (m.work.as_str(), m.edition),
        ("OL1W", vec![(Namespace::ASIN, "B000000002".to_owned())])
    );

    let st = state(&db, vec![Fake::new(Namespace::AUDIBLE)]);
    assert!(matches!(
        identify(&st, &hints(), P).await,
        Err(MetaError::Upstream(_))
    ));
    assert_eq!(ANCHOR, Namespace::OPENLIBRARY);
}

#[sqlx::test(migrations = false)]
async fn an_unmatched_book_takes_its_file_record_and_links_no_id(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let st = state(&db, vec![anchor()]);
    let media = book(&db).await;
    let ed = edition(&db, media, "text").await;
    sqlx::query(r#"INSERT INTO media_field_sources ("mediaId", field, provider) VALUES ($1, 'title', 'file')"#)
        .bind(media)
        .execute(&db)
        .await
        .unwrap();
    let file = json!({"title": "File Title", "overview": "From the OPF", "year": 2003,
        "authors": [{"name": "Una Roe", "id": null}], "isbn13": [ISBN], "format": "epub"});
    let file: &Map<String, Value> = file.as_object().unwrap();
    attach_with(&st, media, Some(ed), None, Some(file), P)
        .await
        .unwrap();
    let row: (String, Option<String>, bool) = sqlx::query_as(
        r#"SELECT title, overview, "metadataRefreshedAt" IS NOT NULL FROM media WHERE id = $1"#,
    )
    .bind(media)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        row,
        ("File Title".into(), Some("From the OPF".into()), true)
    );
    assert_eq!(
        strings(&db, r#"SELECT p.name FROM media_credits c JOIN persons p ON p.id = c."personId" WHERE c."mediaId" = $1 AND c.role = 'author'"#, media).await,
        ["Una Roe"]
    );
    assert_eq!(
        strings(&db, r#"SELECT provider FROM media_field_sources WHERE "mediaId" = $1 AND field = 'overview'"#, media).await,
        ["file"]
    );
    assert_eq!(
        strings(
            &db,
            r#"SELECT count(*)::text FROM media_external_ids WHERE "mediaId" = $1"#,
            media
        )
        .await,
        ["0"]
    );
    assert_eq!(
        strings(
            &db,
            r#"SELECT count(*)::text FROM edition_external_ids WHERE "editionId" = $1"#,
            ed
        )
        .await,
        ["0"]
    );

    sqlx::query(r#"INSERT INTO media_field_sources ("mediaId", field, provider, locked) VALUES ($1, 'title', NULL, true)
        ON CONFLICT ("mediaId", field) DO UPDATE SET provider = NULL, locked = true"#)
        .bind(media)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE media SET title = 'Typed' WHERE id = $1")
        .bind(media)
        .execute(&db)
        .await
        .unwrap();
    attach_with(&st, media, Some(ed), None, Some(file), P)
        .await
        .unwrap();
    assert_eq!(
        strings(&db, r#"SELECT title FROM media WHERE id = $1"#, media).await,
        ["Typed"]
    );
}

#[sqlx::test(migrations = false)]
async fn an_unanchored_book_keeps_its_provider_record_over_its_file(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let gb = Fake::new(Namespace::GOOGLEBOOKS).edition(
        Namespace::GOOGLEBOOKS,
        "gb1",
        json!({"title": "Gamma", "overview": "Provider text", "authors": [{"name": "Sol", "id": null}]}),
    );
    let st = state(&db, vec![anchor(), gb]);
    let media = book(&db).await;
    let ed = edition(&db, media, "text").await;
    sqlx::query(r#"INSERT INTO edition_external_ids ("editionId", "mediaId", provider, value) VALUES ($1, $2, 'googlebooks', 'gb1')"#)
        .bind(ed)
        .bind(media)
        .execute(&db)
        .await
        .unwrap();
    let file = json!({"title": "File Title", "overview": "From the OPF",
        "authors": [{"name": "Una Roe", "id": null}], "format": "epub"});
    let file: &Map<String, Value> = file.as_object().unwrap();
    for _ in 0..2 {
        attach_with(&st, media, Some(ed), None, Some(file), P)
            .await
            .unwrap();
        let row: (String, Option<String>) =
            sqlx::query_as(r#"SELECT title, overview FROM media WHERE id = $1"#)
                .bind(media)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(row, ("Gamma".into(), Some("Provider text".into())));
        assert_eq!(
            strings(&db, r#"SELECT p.name FROM media_credits c JOIN persons p ON p.id = c."personId" WHERE c."mediaId" = $1 AND c.role = 'author'"#, media).await,
            ["Sol"]
        );
    }
}

/// Two books of one series, both at `positions`, in a library; the first holds `OL1W`.
async fn volumes(db: &PgPool, positions: [i32; 2]) -> (i32, (i32, i32)) {
    library(db, 1).await;
    let held = holder_in(db, 1).await;
    let (dup, ed) = book_in(db, 1).await;
    sqlx::query("INSERT INTO collections (id, name) VALUES (1, 'Cycle')")
        .execute(db)
        .await
        .unwrap();
    for (m, p) in [(held, positions[0]), (dup, positions[1])] {
        sqlx::query(r#"INSERT INTO collection_entries ("collectionId", "mediaId", position) VALUES (1, $1, $2)"#)
            .bind(m)
            .bind(p)
            .execute(db)
            .await
            .unwrap();
    }
    (held, (dup, ed))
}

#[sqlx::test(migrations = false)]
async fn two_volumes_sharing_a_work_stay_two_and_a_duplicate_keeps_its_series_entry(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let st = state(&db, vec![anchor()]);
    let (held, (dup, ed)) = volumes(&db, [1, 2]).await;
    attach(&st, dup, Some(ed), &matched(&[]), P).await.unwrap();
    let alive: i64 = sqlx::query_scalar("SELECT count(*) FROM media")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(alive, 2, "another position of the series is another book");
    sqlx::query(r#"UPDATE collection_entries SET position = 1 WHERE "mediaId" = $1"#)
        .bind(dup)
        .execute(&db)
        .await
        .unwrap();
    attach(&st, dup, Some(ed), &matched(&[]), P).await.unwrap();
    let left: Vec<(i32, Option<String>)> = sqlx::query_as(
        r#"SELECT "mediaId", position::text FROM collection_entries WHERE "collectionId" = 1"#,
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(left.len(), 1, "same position: a duplicate, absorbed");
    assert_eq!(left[0].0, held, "the holder keeps the series entry");
}

/// The anchor's work `OL1W` carries `entries` as its series; the media sits in the listed series `9` at 5.
async fn listed_attach(db: &PgPool, entries: Value) -> i32 {
    let (f, _, series) = super::route_tests::sample();
    let mut ol = anchor();
    ol.works.insert(
        "OL1W".into(),
        json!({"title": "Alpha", "series": entries.to_string().replace("SERIES", series.as_str())
            .parse::<Value>().unwrap()}),
    );
    let st = state(db, vec![ol, f]);
    st.plugins.namespaces.edit(|k| {
        k.declare("fliks.sample:work", "Work", "^[0-9]+$", "preserve");
        k.declare("fliks.sample:series", "Series", "^[0-9]+$", "preserve");
    });
    let media = book(db).await;
    sqlx::query("INSERT INTO collections (id, name) VALUES (9, 'Cycle')")
        .execute(db)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO collection_external_ids ("collectionId", provider, value) VALUES (9, 'fliks.sample:series', '9')"#)
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO collection_entries ("collectionId", "mediaId", position) VALUES (9, $1, 5)"#,
    )
    .bind(media)
    .execute(db)
    .await
    .unwrap();
    attach(&st, media, None, &matched(&[]), P).await.unwrap();
    media
}

#[sqlx::test(migrations = false)]
async fn a_listed_series_keeps_its_position_and_ignores_the_other_series_ids(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let media = listed_attach(
        &db,
        json!([{"name": "Other", "position": "1", "id": "8", "namespace": "SERIES"},
               {"name": "Cycle", "position": "2", "id": "9", "namespace": "SERIES"}]),
    )
    .await;
    let rows: Vec<(i32, Option<String>)> = sqlx::query_as(
        r#"SELECT "collectionId", position::text FROM collection_entries WHERE "mediaId" = $1"#,
    )
    .bind(media)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(rows, [(9, Some("5".into()))]);
    let others: i64 = sqlx::query_scalar("SELECT count(*) FROM collections WHERE id <> 9")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(others, 0);
}

#[sqlx::test(migrations = false)]
async fn a_merge_never_nulls_a_position(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let media = listed_attach(
        &db,
        json!([{"name": "Cycle", "id": "9", "namespace": "SERIES"}]),
    )
    .await;
    let at: Option<String> =
        sqlx::query_scalar(r#"SELECT position::text FROM collection_entries WHERE "mediaId" = $1"#)
            .bind(media)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(at.as_deref(), Some("5"));
}

const FIVE: [&str; 5] = [
    "9780306406157",
    "9781861972712",
    "9780140449136",
    "9780743273565",
    "9780679783268",
];

/// A file-less book holding the plugin work `1` and an edition with no id, as the creation core makes it.
async fn volume(st: &AppState, db: &PgPool) -> (i32, i32) {
    super::route_tests::declare(st).await;
    let media = book(db).await;
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'book', 'fliks.sample:work', '1')"#)
        .bind(media)
        .execute(db)
        .await
        .unwrap();
    (media, edition(db, media, "text").await)
}

async fn stamped(db: &PgPool, media: i32) -> (bool, bool) {
    sqlx::query_as(
        r#"SELECT "metadataRefreshedAt" IS NOT NULL, monitored FROM media WHERE id = $1"#,
    )
    .bind(media)
    .fetch_one(db)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_fileless_volume_is_enriched_unanchored_with_at_most_three_isbns(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let (mut f, _, _) = super::route_tests::sample();
    f.works.get_mut("1").unwrap()["isbn13"] = json!(FIVE);
    let st = state(&db, vec![anchor(), f]);
    let (media, ed) = volume(&st, &db).await;
    crate::ingest::books::identify_media(&st, media)
        .await
        .ok()
        .unwrap();
    assert_eq!(stamped(&db, media).await, (true, true));
    let title: String = sqlx::query_scalar("SELECT title FROM media WHERE id = $1")
        .bind(media)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(title, "Alpha");
    let linked = strings(
        &db,
        r#"SELECT value FROM edition_external_ids WHERE "editionId" = $1 AND provider = 'isbn'"#,
        ed,
    )
    .await;
    assert_eq!(linked.len(), 3);
    assert!(strings(&db, r#"SELECT value FROM media_external_ids WHERE "mediaId" = $1 AND provider = 'openlibrary'"#, media).await.is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_fileless_volume_the_anchor_knows_by_isbn_is_anchored(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let (f, _, _) = super::route_tests::sample();
    let ol = anchor().find(Namespace::ISBN, ISBN, "OL1W");
    let st = state(&db, vec![ol, f]);
    let (media, _) = volume(&st, &db).await;
    crate::ingest::books::identify_media(&st, media)
        .await
        .ok()
        .unwrap();
    let work = strings(
        &db,
        r#"SELECT value FROM media_external_ids WHERE "mediaId" = $1 AND provider = 'openlibrary'"#,
        media,
    )
    .await;
    assert_eq!(work, ["OL1W"]);
}

#[sqlx::test(migrations = false)]
async fn an_outage_leaves_a_fileless_volume_unstamped_and_a_missing_work_unmonitors_it(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let (mut f, _, _) = super::route_tests::sample();
    f.broken = true;
    let st = state(&db, vec![anchor(), f]);
    let (media, _) = volume(&st, &db).await;
    let err = crate::ingest::books::identify_media(&st, media)
        .await
        .err()
        .unwrap();
    assert!(err.retry);
    assert_eq!(stamped(&db, media).await, (false, true));

    let (mut f, _, _) = super::route_tests::sample();
    f.works.clear();
    let st = state(&db, vec![anchor(), f]);
    crate::ingest::books::identify_media(&st, media)
        .await
        .ok()
        .unwrap();
    assert_eq!(stamped(&db, media).await, (true, false));
}

#[sqlx::test(migrations = false)]
async fn a_wake_during_a_pass_queues_one_more_and_an_outage_ends_the_pass(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let (mut f, _, _) = super::route_tests::sample();
    f.broken = true;
    let st = state(&db, vec![anchor(), f]);
    let (media, _) = volume(&st, &db).await;
    crate::tasks::spawn(&st);
    crate::ingest::books::wake_drain(&st);
    crate::ingest::books::wake_drain(&st);
    for _ in 0..100 {
        let retried: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM tasks WHERE kind = 'BookDrain' AND state = 'queued' AND attempt > 0",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        if retried == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let drains: i64 = sqlx::query_scalar("SELECT count(*) FROM tasks WHERE kind = 'BookDrain'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(drains, 1, "the outage left one task waiting for its retry");
    assert_eq!(stamped(&db, media).await, (false, true));
}

#[sqlx::test(migrations = false)]
async fn a_forbidden_find_by_neither_ends_the_pass_nor_stalls_a_file_import(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let (f, _, _) = super::route_tests::sample();
    let mut gb = Fake::new(Namespace::GOOGLEBOOKS);
    gb.find_fails = Some(403);
    let st = state(&db, vec![anchor(), gb, f]);
    let (media, _) = volume(&st, &db).await;
    crate::tasks::spawn(&st);
    crate::ingest::books::wake_drain(&st);
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        if stamped(&db, media).await.0 {
            break;
        }
    }
    assert_eq!(stamped(&db, media).await, (true, true));
    let strong = BookHints {
        isbns: vec![ISBN.into()],
        ..hints()
    };
    assert!(identify(&st, &strong, P).await.is_ok());
}

#[sqlx::test(migrations = false)]
async fn a_cold_volume_held_under_an_open_library_id_is_absorbed_without_a_search(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let (f, _, _) = super::route_tests::sample();
    let ol = anchor().find(Namespace::ISBN, ISBN, "OL1W");
    let searches = ol.calls.clone();
    let st = state(&db, vec![ol, f]);
    library(&db, 1).await;
    let held = holder_in(&db, 1).await;
    let (media, _) = volume(&st, &db).await;
    sqlx::query(r#"UPDATE media SET "libraryId" = 1 WHERE id = $1"#)
        .bind(media)
        .execute(&db)
        .await
        .unwrap();
    let owner = crate::ingest::books::identify_media(&st, media)
        .await
        .ok()
        .unwrap();
    let gone: i64 = sqlx::query_scalar("SELECT count(*) FROM media WHERE id = $1")
        .bind(media)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!((owner, gone), (held, 0));
    assert!(!searches.lock_clean().iter().any(|c| c == "search"));
}

#[sqlx::test(migrations = false)]
async fn held_answers_by_id_alone_for_the_callers_that_pass_no_isbn_or_position(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    library(&db, 1).await;
    let holder = holder_in(&db, 1).await;
    let got = super::held(&db, Namespace::OPENLIBRARY, "OL1W", &[], None)
        .await
        .unwrap();
    assert_eq!(
        got,
        Some(super::Held {
            media: holder,
            by: super::By::Id
        })
    );
    let none = super::held(&db, Namespace::OPENLIBRARY, "OL2W", &[], None)
        .await
        .unwrap();
    assert_eq!(none, None);
}

#[sqlx::test(migrations = false)]
async fn a_work_snapshot_within_its_ttl_is_served_without_a_call(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let (f, work, _) = super::route_tests::sample();
    let calls = f.calls.clone();
    let st = state(&db, vec![f]);
    let lang = fliks_domain::metadata::language::resolve(None, None);
    for _ in 0..2 {
        st.metadata
            .work(work, MediaKind::Book, "1", &lang, P)
            .await
            .unwrap();
    }
    assert_eq!(
        calls.lock_clean().iter().filter(|c| *c == "work").count(),
        1
    );
}

#[sqlx::test(migrations = false)]
async fn a_provider_never_replaces_the_poster_a_file_wrote(db: PgPool) {
    crate::db::migrate(&db).await.unwrap();
    let isbns = [
        "9780306406157",
        "9780306406164",
        "9780306406171",
        "9780306406188",
    ];
    let mut ol = anchor();
    for (n, isbn) in isbns.iter().enumerate() {
        ol.works.insert(
            format!("OL{}W", n + 2),
            json!({"title": format!("Alpha {n}"), "authors": [{"name": "Una Roe", "id": "OL7A"}]}),
        );
        ol = ol.edition(
            Namespace::ISBN,
            isbn,
            json!({"externalId": format!("OL{n}M"), "title": format!("Alpha {n}"),
                   "posterUrl": "http://img/a.jpg", "isbn13": [isbn]}),
        );
    }
    let st = state(&db, vec![ol]);
    let poster = |url: Option<&'static str>| {
        let db = db.clone();
        async move {
            let media = book(&db).await;
            sqlx::query(r#"UPDATE media SET "posterUrl" = $2 WHERE id = $1"#)
                .bind(media)
                .bind(url)
                .execute(&db)
                .await
                .unwrap();
            media
        }
    };
    let file = poster(Some("/api/images/media/1/poster?v=f")).await;
    let hand = poster(Some("/api/images/media/2/poster?v=h")).await;
    sqlx::query(r#"INSERT INTO media_field_sources ("mediaId", field, provider, locked) VALUES ($1, 'posterUrl', NULL, true)"#)
        .bind(hand)
        .execute(&db)
        .await
        .unwrap();
    let marked = poster(Some("/api/images/media/3/poster?v=m")).await;
    sqlx::query(r#"INSERT INTO media_field_sources ("mediaId", field, provider) VALUES ($1, 'posterUrl', 'file')"#)
        .bind(marked)
        .execute(&db)
        .await
        .unwrap();
    let empty = poster(None).await;
    for (n, media) in [file, hand, marked, empty].into_iter().enumerate() {
        let ed = edition(&db, media, "text").await;
        let m = BookMatch {
            work: format!("OL{}W", n + 2),
            edition: vec![(Namespace::ISBN, isbns[n].to_owned())],
            confidence: 100,
        };
        for _ in 0..2 {
            attach(&st, media, Some(ed), &m, P).await.unwrap();
        }
    }
    let url = |m: i32| {
        let db = db.clone();
        async move {
            sqlx::query_scalar::<_, Option<String>>(
                r#"SELECT "posterUrl" FROM media WHERE id = $1"#,
            )
            .bind(m)
            .fetch_one(&db)
            .await
            .unwrap()
        }
    };
    assert_eq!(
        url(file).await.as_deref(),
        Some("/api/images/media/1/poster?v=f")
    );
    assert_eq!(
        url(hand).await.as_deref(),
        Some("/api/images/media/2/poster?v=h")
    );
    assert_eq!(
        url(marked).await.as_deref(),
        Some("/api/images/media/3/poster?v=m")
    );
    assert_eq!(url(empty).await.as_deref(), Some("http://img/a.jpg"));
}
