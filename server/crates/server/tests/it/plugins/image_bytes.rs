//! Images a provider serves itself (`provider-plugins.md` rule 18e, `image-store.md` rule 31).
use super::harness::*;
use serde_json::{Value, json};
use std::time::Duration;

const NS: &str = "org.example.anime:aid";
const POSTER: &str = "plugin://org.example.anime/poster%2F1";

/// The fixture installed with `edit` applied to its manifest, and a series library.
async fn up(tag: &str, edit: impl FnOnce(&mut Value)) -> Option<(Scratch, H)> {
    let w = wasm("fixture_provider")?;
    let s = Scratch::create(tag).await?;
    let h = harness(&s, tag, |_| {}).await;
    allow_unsigned(&h).await;
    let mut m = template("fixture-provider");
    edit(&mut m);
    let r = h.install(&pack(&m, "0.1.0", &w, None)).await;
    assert_eq!(r["status"], "active", "{r}");
    for q in [
        "INSERT INTO quality_profiles (id, name, cutoff, items) VALUES (1, 'P', 18, '[]') ON CONFLICT (id) DO NOTHING",
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'Series', '["series"]'::jsonb)"#,
        r#"INSERT INTO library_folders ("libraryId", path) VALUES (1, '/tmp/fliks-image-bytes/Series')"#,
    ] {
        sqlx::query(q).execute(&h.st.db).await.unwrap();
    }
    Some((s, h))
}

async fn held(h: &H, id: i32) {
    sqlx::query(
        r#"INSERT INTO media (id, title, type, "libraryId") VALUES ($1, 'm', 'series', 1)"#,
    )
    .bind(id)
    .execute(&h.st.db)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES ($1, 'series', $2, '1')"#)
        .bind(id)
        .bind(NS)
        .execute(&h.st.db)
        .await
        .unwrap();
}

async fn poster(h: &H, id: i32) -> Option<String> {
    sqlx::query_scalar(r#"SELECT "posterUrl" FROM media WHERE id = $1"#)
        .bind(id)
        .fetch_one(&h.st.db)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_import_stores_the_poster_the_plugin_serves() {
    let Some((s, h)) = up("imgbytes", |_| {}).await else {
        return;
    };
    let (st, d) = h
        .call(
            "GET",
            &format!("/api/metadata/{NS}/tv/1"),
            Some(&h.admin),
            None,
        )
        .await;
    assert_eq!((st, &d["posterUrl"]), (200, &json!(POSTER)), "{d}");
    let (st, r) = h
        .call(
            "POST",
            "/api/media/import",
            Some(&h.admin),
            Some(
                json!({"type": "series", "provider": NS, "externalId": "1", "qualityProfileId": 1}),
            ),
        )
        .await;
    assert_eq!(st, 201, "{r}");
    let id = i32::try_from(r["id"].as_i64().unwrap()).unwrap();
    let mut url = None;
    for _ in 0..100 {
        url = poster(&h, id).await;
        if url
            .as_deref()
            .is_some_and(|u| u.starts_with("/api/images/"))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let url = url.unwrap();
    assert!(
        url.starts_with(&format!("/api/images/media/{id}/poster?v=")),
        "{url}"
    );
    let side =
        h.st.images
            .root()
            .join(format!("media/{id}/poster.src.json"));
    let side: Value = serde_json::from_slice(&std::fs::read(side).unwrap()).unwrap();
    assert_eq!(side["url"], POSTER);
    h.finish().await;
    s.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reference_candidate_is_previewed_and_applied_and_a_subdomain_is_not_listed() {
    // Holding network.internal does not make an unsigned plugin bundled: its hosts stay exact.
    let Some((s, h)) = up("imgbytescand", |m| m["network"] = json!({"internal": true})).await
    else {
        return;
    };
    held(&h, 300).await;
    let (st, r) = h
        .call(
            "GET",
            "/api/media/300/images/poster/candidates",
            Some(&h.admin),
            None,
        )
        .await;
    assert_eq!(st, 200, "{r}");
    let previews: Vec<String> = r["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["previewUrl"].as_str())
        .map(|p| fliks_server::images::guard::unkey(p.split('?').next().unwrap()))
        .collect();
    assert_eq!(previews.len(), 2, "{r}");
    assert!(
        previews.iter().any(|p| p.contains("cdn.example.org/p.jpg")),
        "{r}"
    );
    assert!(!previews.iter().any(|p| p.contains("img.cdn")), "{r}");
    let own = r["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["previewUrl"].as_str().unwrap().ends_with("/preview"))
        .unwrap_or_else(|| panic!("no reference candidate: {r}"));
    let cid = own["id"].as_str().unwrap();
    let (st, _, body) = h
        .raw(
            "GET",
            &format!("/api/media/300/images/poster/candidates/{cid}/preview"),
            Some(&h.admin),
            None,
        )
        .await;
    assert_eq!(st, 200);
    assert!(body.starts_with(b"\x89PNG"), "the plugin's bytes");
    let (st, _, _) = h
        .raw(
            "GET",
            &format!("/api/media/300/images/poster/candidates/{cid}/preview"),
            None,
            None,
        )
        .await;
    assert_eq!(st, 401, "the preview is authenticated");
    let (st, r) = h
        .call(
            "PUT",
            "/api/media/300/images/poster",
            Some(&h.admin),
            Some(json!({"candidateId": cid})),
        )
        .await;
    assert_eq!(st, 200, "{r}");
    assert!(
        r["url"]
            .as_str()
            .unwrap()
            .starts_with("/api/images/media/300/poster/"),
        "{r}"
    );
    h.finish().await;
    s.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_image_bytes_a_plugin_value_is_dropped() {
    let Some((s, h)) = up("imgbytesnone", |m| {
        m["provider"]["kinds"]["series"] =
            json!(["search", "work", "children", "findBy", "images"]);
    })
    .await
    else {
        return;
    };
    let (st, d) = h
        .call(
            "GET",
            &format!("/api/metadata/{NS}/tv/1"),
            Some(&h.admin),
            None,
        )
        .await;
    assert_eq!((st, &d["title"]), (200, &json!("Sample")), "{d}");
    assert!(d["posterUrl"].is_null(), "{d}");
    held(&h, 301).await;
    let (st, r) = h
        .call(
            "GET",
            "/api/media/301/images/poster/candidates",
            Some(&h.admin),
            None,
        )
        .await;
    assert_eq!(st, 200, "{r}");
    let list = r["candidates"].as_array().unwrap();
    assert_eq!(list.len(), 1, "only the exact image host: {r}");
    assert!(
        list[0]["previewUrl"]
            .as_str()
            .unwrap()
            .starts_with("/api/images/remote/")
    );
    h.finish().await;
    s.finish().await;
}
