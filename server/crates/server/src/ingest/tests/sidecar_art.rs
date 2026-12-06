//! Sidecar art of an existing media (`ingest.md` rule 68, `media-write.md` rules 20 and 111).
use super::*;
use crate::media::write::artwork::auto::{When, fill};
use fliks_domain::metadata::field::Field;

type Slots = (Option<String>, Option<String>, Option<String>);

fn jpg(p: &Path, shade: u8) {
    let mut out = vec![];
    image::RgbImage::from_pixel(60, 90, image::Rgb([shade; 3]))
        .write_to(
            &mut std::io::Cursor::new(&mut out),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
    touch(p, &out);
}

async fn slots(c: &Ctx, m: i32) -> Slots {
    sqlx::query_as(r#"SELECT "posterUrl", "fanartUrl", "logoUrl" FROM media WHERE id = $1"#)
        .bind(m)
        .fetch_one(&c.st.db)
        .await
        .unwrap()
}

async fn sources(c: &Ctx, m: i32) -> Vec<(String, Option<String>, bool)> {
    sqlx::query_as(
        r#"SELECT field, provider, locked FROM media_field_sources WHERE "mediaId" = $1
           AND field IN ('posterUrl', 'fanartUrl', 'logoUrl') ORDER BY field"#,
    )
    .bind(m)
    .fetch_all(&c.st.db)
    .await
    .unwrap()
}

/// A movie in `<lib>/<folder>/<folder>.mkv`, its file on disk.
async fn movie(c: &Ctx, lib: &Path, l: i32, folder: &str) -> i32 {
    let m = media(c, l, folder, "movie").await;
    let name = format!("{folder}.mkv");
    touch(&lib.join(folder).join(&name), b"x");
    file_row(c, m, &name).await;
    m
}

async fn file_candidate(c: &Ctx, m: i32, slot: &str) -> bool {
    let uri = format!("/api/media/{m}/images/{slot}/candidates");
    let (s, b) = call(c, "GET", &uri, &c.admin, json!({})).await;
    assert_eq!(s, 200, "{b}");
    b["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["origin"] == "file")
}

async fn until_poster_and(c: &Ctx, m: i32, done: impl Fn(&Slots) -> bool) -> Slots {
    for _ in 0..100 {
        let s = slots(c, m).await;
        if done(&s) {
            return s;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    slots(c, m).await
}

#[sqlx::test(migrations = false)]
async fn art_added_after_creation_lands_at_a_rescan(pool: PgPool) {
    let c = ctx(pool).await;
    let lib = c.dir.join("films");
    let l = library(&c, "F", &lib, r#"["movie"]"#).await;
    let dir = lib.join("Placeholder Film (2001)");
    let file = dir.join("Placeholder Film (2001).mkv");
    touch(&file, b"x");
    jpg(&dir.join("Placeholder Film (2001)-poster.jpg"), 10);
    let (s, b) = call(
        &c,
        "POST",
        "/api/imports/library/orphans/relink",
        &c.admin,
        json!({"libraryId": l, "type": "movie", "folderName": "Placeholder Film (2001)",
               "files": [{"filePath": file}]}),
    )
    .await;
    assert_eq!(s, 201, "{b}");
    let m = b["mediaId"].as_i64().unwrap() as i32;
    assert!(slots(&c, m).await.0.is_some());
    assert_eq!(
        sources(&c, m).await,
        [("posterUrl".into(), Some("file".into()), false)]
    );

    jpg(&dir.join("fanart.jpg"), 20);
    jpg(&dir.join("clearlogo.jpg"), 30);
    let (s, b) = call(
        &c,
        "POST",
        &format!("/api/media/{m}/rescan"),
        &c.admin,
        json!({}),
    )
    .await;
    assert_eq!(s, 201, "{b}");
    let (poster, fanart, logo) = until_poster_and(&c, m, |s| s.1.is_some() && s.2.is_some()).await;
    assert!(poster.is_some() && fanart.is_some() && logo.is_some());
    assert!(
        sources(&c, m)
            .await
            .iter()
            .all(|(_, p, locked)| p.as_deref() == Some("file") && !locked)
    );
}

#[sqlx::test(migrations = false)]
async fn a_held_slot_keeps_its_image_and_its_files(pool: PgPool) {
    let c = ctx(pool).await;
    let lib = c.dir.join("films");
    let l = library(&c, "F", &lib, r#"["movie"]"#).await;
    let m = movie(&c, &lib, l, "Placeholder").await;
    sqlx::query(
        r#"UPDATE media SET "posterUrl" = '/picked', "fanartUrl" = '/provider', "logoUrl" = '/typed'
           WHERE id = $1"#,
    )
    .bind(m)
    .execute(&c.st.db)
    .await
    .unwrap();
    crate::media::field_sources::lock(&c.st.db, m, Field::PosterUrl)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO media_field_sources ("mediaId", field, provider) VALUES ($1, 'fanartUrl', 'tmdb')"#,
    )
    .bind(m)
    .execute(&c.st.db)
    .await
    .unwrap();
    for name in ["Placeholder-poster.jpg", "fanart.jpg", "logo.jpg"] {
        jpg(&lib.join("Placeholder").join(name), 40);
    }
    fill(&c.st, m, When::Rescan).await;
    assert_eq!(
        slots(&c, m).await,
        (
            Some("/picked".into()),
            Some("/provider".into()),
            Some("/typed".into())
        )
    );
    let stored = c.dir.join(format!("data/media/{m}"));
    assert!(fs::read_dir(stored).map_or(true, |mut d| d.next().is_none()));
}

#[sqlx::test(migrations = false)]
async fn a_changed_sidecar_replaces_the_file_image(pool: PgPool) {
    let c = ctx(pool).await;
    let lib = c.dir.join("films");
    let l = library(&c, "F", &lib, r#"["movie"]"#).await;
    let m = movie(&c, &lib, l, "Placeholder").await;
    let poster = lib.join("Placeholder/poster.jpg");
    jpg(&poster, 10);
    fill(&c.st, m, When::Rescan).await;
    let first = slots(&c, m).await.0.unwrap();

    jpg(&poster, 200);
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
    fs::File::options()
        .write(true)
        .open(&poster)
        .unwrap()
        .set_modified(later)
        .unwrap();
    fill(&c.st, m, When::Rescan).await;
    let second = slots(&c, m).await.0.unwrap();
    assert_ne!(first, second);

    let stamp = "SELECT \"updatedAt\"::text FROM media WHERE id = $1";
    let at = || async {
        sqlx::query_scalar::<_, String>(stamp)
            .bind(m)
            .fetch_one(&c.st.db)
            .await
            .unwrap()
    };
    let before = at().await;
    fill(&c.st, m, When::Rescan).await;
    assert_eq!(
        (slots(&c, m).await.0.unwrap(), at().await),
        (second, before)
    );
}

#[sqlx::test(migrations = false)]
async fn a_root_movie_reads_only_art_named_after_it(pool: PgPool) {
    let c = ctx(pool).await;
    let lib = c.dir.join("films");
    let l = library(&c, "F", &lib, r#"["movie"]"#).await;
    let m = media(&c, l, "Placeholder", "movie").await;
    sqlx::query(r#"UPDATE media SET "folderName" = '' WHERE id = $1"#)
        .bind(m)
        .execute(&c.st.db)
        .await
        .unwrap();
    touch(&lib.join("Placeholder.mkv"), b"x");
    file_row(&c, m, "Placeholder.mkv").await;
    jpg(&lib.join("poster.jpg"), 10);
    jpg(&lib.join("clearlogo.jpg"), 20);
    fill(&c.st, m, When::Rescan).await;
    assert_eq!(slots(&c, m).await, (None, None, None));
    assert!(!file_candidate(&c, m, "poster").await);

    jpg(&lib.join("Placeholder-poster.jpg"), 30);
    assert!(file_candidate(&c, m, "poster").await);
    fill(&c.st, m, When::Rescan).await;
    let (poster, _, logo) = slots(&c, m).await;
    assert!(poster.is_some() && logo.is_none());
}

#[sqlx::test(migrations = false)]
async fn a_series_reads_its_own_folder_not_a_season_folder(pool: PgPool) {
    let c = ctx(pool).await;
    let lib = c.dir.join("shows");
    let l = library(&c, "S", &lib, r#"["series"]"#).await;
    let m = media(&c, l, "Placeholder Show", "series").await;
    let show = lib.join("Placeholder Show");
    touch(&show.join("Season 01/Placeholder Show S01E01.mkv"), b"x");
    file_row(&c, m, "Season 01/Placeholder Show S01E01.mkv").await;
    jpg(&show.join("poster.jpg"), 10);
    jpg(&show.join("Season 01/fanart.jpg"), 20);
    fill(&c.st, m, When::Rescan).await;
    let (poster, fanart, _) = slots(&c, m).await;
    assert!(poster.is_some() && fanart.is_none());
    assert!(!file_candidate(&c, m, "fanart").await);
}

#[sqlx::test(migrations = false)]
async fn a_refresh_of_an_unmatched_movie_reads_its_sidecar_art(pool: PgPool) {
    let c = ctx(pool).await;
    let lib = c.dir.join("films");
    let l = library(&c, "F", &lib, r#"["movie"]"#).await;
    let m = movie(&c, &lib, l, "Placeholder").await;
    jpg(&lib.join("Placeholder/Placeholder-poster.jpg"), 10);
    let (s, b) = call(
        &c,
        "POST",
        &format!("/api/media/{m}/refresh"),
        &c.admin,
        json!({}),
    )
    .await;
    assert_eq!(s, 201, "{b}");
    assert!(until_poster_and(&c, m, |s| s.0.is_some()).await.0.is_some());
}

fn jpeg_bytes() -> Vec<u8> {
    let mut out = vec![];
    image::RgbImage::from_pixel(60, 90, image::Rgb([9; 3]))
        .write_to(
            &mut std::io::Cursor::new(&mut out),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
    out
}

/// A probed movie whose frame the fake engine captures; returns the media id.
async fn framed_movie(c: &Ctx) -> i32 {
    let lib = c.dir.join("lib");
    let l = library(c, "L", &lib, r#"["movie"]"#).await;
    let m = movie(c, &lib, l, "Film").await;
    sqlx::query(r#"UPDATE media_files SET "streamInfo" = $1 WHERE "mediaId" = $2"#)
        .bind(probe_ok()["info"].clone())
        .bind(m)
        .execute(&c.st.db)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version)
           SELECT i.id, f.id, $1, 0 FROM items i, media_files f
           WHERE i."mediaId" = $1 AND f."mediaId" = $1"#,
    )
    .bind(m)
    .execute(&c.st.db)
    .await
    .unwrap();
    c.fake
        .script("POST", "/v1/jobs", vec![ok(json!({"jobId": "j1"}))]);
    c.fake.script(
        "GET",
        "/v1/jobs/j1",
        vec![ok(json!({"jobId": "j1", "kind": "Still", "mediaFileId": 1, "priority": "high",
            "state": "done", "pct": 1.0, "createdMs": 1.0,
            "result": {"type": "Still", "still": {"mime": "image/jpeg", "bytes": 1, "atSeconds": 2.0}}}))],
    );
    c.fake.script(
        "GET",
        "/v1/stills/1/j1",
        vec![crate::engine::testkit::bytes(jpeg_bytes())],
    );
    m
}

async fn framed_ctx(pool: PgPool) -> Ctx {
    let mut features = RUNTIME.to_vec();
    features.push("still");
    ctx_hello(pool, None, hello_body(&features, "x")).await
}

fn still_priorities(c: &Ctx) -> Vec<Value> {
    c.fake
        .seen("POST", "/v1/jobs")
        .iter()
        .filter(|j| j.body["kind"]["type"] == "Still")
        .map(|j| j.body["priority"].clone())
        .collect()
}

#[sqlx::test(migrations = false)]
async fn an_attended_frame_capture_is_submitted_high(pool: PgPool) {
    let c = framed_ctx(pool).await;
    let m = framed_movie(&c).await;
    let uri = format!("/api/media/{m}/images/fanart/still");
    let (s, b) = call(&c, "POST", &uri, &c.admin, json!({"atSeconds": 2})).await;
    assert_eq!(s, 200, "{b}");
    assert_eq!(still_priorities(&c), [json!("high")]);
}

#[sqlx::test(migrations = false)]
async fn a_frame_preview_is_submitted_high(pool: PgPool) {
    let c = framed_ctx(pool).await;
    let m = framed_movie(&c).await;
    let uri = format!("/api/media/{m}/images/fanart/candidates/capture/preview");
    let (s, _) = call(&c, "GET", &uri, &c.admin, json!({})).await;
    assert_eq!(s, 200);
    assert_eq!(still_priorities(&c), [json!("high")]);
}

#[sqlx::test(migrations = false)]
async fn an_automatic_frame_is_submitted_low(pool: PgPool) {
    let c = framed_ctx(pool).await;
    let m = framed_movie(&c).await;
    fill(&c.st, m, When::Refresh).await;
    assert_eq!(still_priorities(&c), [json!("low")]);
}

async fn poster_of(c: &Ctx, m: i32) -> (Option<String>, Option<String>) {
    sqlx::query_as(
        r#"SELECT "posterUrl", (SELECT provider FROM media_field_sources
             WHERE "mediaId" = $1 AND field = 'posterUrl') FROM media WHERE id = $1"#,
    )
    .bind(m)
    .fetch_one(&c.st.db)
    .await
    .unwrap()
}

/// A movie with poster `url`, sourced by `src` (provider, locked).
async fn posted(
    c: &Ctx,
    l: i32,
    lib: &Path,
    folder: &str,
    url: Option<&str>,
    src: Option<(&str, bool)>,
) -> i32 {
    let m = movie(c, lib, l, folder).await;
    sqlx::query(r#"UPDATE media SET "posterUrl" = $2 WHERE id = $1"#)
        .bind(m)
        .bind(url)
        .execute(&c.st.db)
        .await
        .unwrap();
    if let Some((provider, locked)) = src {
        sqlx::query(r#"INSERT INTO media_field_sources ("mediaId", field, provider, locked) VALUES ($1, 'posterUrl', $2, $3)"#)
            .bind(m)
            .bind(provider)
            .bind(locked)
            .execute(&c.st.db)
            .await
            .unwrap();
    }
    m
}

#[sqlx::test(migrations = false)]
async fn a_late_embedded_cover_wins_in_either_order_and_survives_a_refresh(pool: PgPool) {
    use crate::{ingest::books::store_cover_over, media::field_sources::provider_may_write_poster};
    use fliks_domain::external_id::Namespace;
    let c = ctx(pool).await;
    let lib = c.dir.join("lib");
    let l = library(&c, "L", &lib, r#"["movie"]"#).await;
    let jpeg = jpeg_bytes();
    let mb = Namespace::parse("musicbrainz").unwrap();
    let embedded = |p: &Option<String>| {
        p.as_deref()
            .is_some_and(|u| u.starts_with("/api/images/media/"))
    };
    // Cover first: the provider's poster rule leaves it alone.
    let first = posted(&c, l, &lib, "A", None, None).await;
    store_cover_over(&c.st, first, &jpeg, true).await;
    assert!(
        !provider_may_write_poster(&c.st.db, first, Some(mb))
            .await
            .unwrap()
    );
    // Identification first: the late cover replaces the provider's poster, and a refresh does not take it back.
    let late = posted(
        &c,
        l,
        &lib,
        "B",
        Some("provider"),
        Some(("musicbrainz", false)),
    )
    .await;
    assert!(
        provider_may_write_poster(&c.st.db, late, Some(mb))
            .await
            .unwrap()
    );
    store_cover_over(&c.st, late, &jpeg, true).await;
    let (poster, source) = poster_of(&c, late).await;
    assert!(embedded(&poster), "{poster:?}");
    assert_eq!(source.as_deref(), Some("file"));
    assert!(
        !provider_may_write_poster(&c.st.db, late, Some(mb))
            .await
            .unwrap()
    );
    assert!(
        !provider_may_write_poster(&c.st.db, late, None)
            .await
            .unwrap()
    );
    // The folder image that follows the embedded cover does not replace it.
    let folder = {
        let mut out = vec![];
        image::RgbImage::from_pixel(60, 90, image::Rgb([200; 3]))
            .write_to(
                &mut std::io::Cursor::new(&mut out),
                image::ImageFormat::Jpeg,
            )
            .unwrap();
        out
    };
    let before = poster_of(&c, late).await;
    store_cover_over(&c.st, late, &folder, true).await;
    store_cover_over(&c.st, first, &folder, true).await;
    assert_eq!(poster_of(&c, late).await, before);
    // A user's poster and a locked one are never replaced.
    let user = posted(&c, l, &lib, "C", Some("user"), None).await;
    let locked = posted(&c, l, &lib, "D", Some("mine"), Some(("musicbrainz", true))).await;
    for m in [user, locked] {
        store_cover_over(&c.st, m, &jpeg, true).await;
    }
    assert_eq!(poster_of(&c, user).await.0.as_deref(), Some("user"));
    assert_eq!(poster_of(&c, locked).await.0.as_deref(), Some("mine"));
    // Without the identification-first flag a provider poster stays.
    let plain = posted(
        &c,
        l,
        &lib,
        "E",
        Some("provider"),
        Some(("musicbrainz", false)),
    )
    .await;
    store_cover_over(&c.st, plain, &jpeg, false).await;
    assert_eq!(poster_of(&c, plain).await.0.as_deref(), Some("provider"));
}
