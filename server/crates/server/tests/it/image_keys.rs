//! Keys in image URLs: the SQL face, the Rust face, serving, the CHECKs and the boot repair.
use crate::fakes::jpeg;
use axum::{Router, body::Body, http::Request};
use fliks_server::{
    config::Config,
    images::{
        self,
        keys::Keys,
        paths::{Size, Target, Variant},
    },
    paths::data_dir,
    state::AppState,
};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";
const VECTORS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/image-keys/vectors.json"
);

async fn up(pool: &PgPool) -> (Router, AppState) {
    fliks_server::db::migrate(pool).await.unwrap();
    let st = AppState::new(pool.clone(), Config::from_lookup(|_| None), SECRET);
    (images::router().with_state(st.clone()), st)
}

async fn status(app: &Router, uri: &str) -> u16 {
    app.clone()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status()
        .as_u16()
}

/// The vectors' pads replace the generated ones.
async fn fixed_pads(pool: &PgPool, v: &Value) {
    for p in ["image", "abs"] {
        sqlx::query("UPDATE image_keys SET ipad = decode($1, 'hex'), opad = decode($2, 'hex') WHERE purpose = $3")
            .bind(v[p]["ipad"].as_str().unwrap())
            .bind(v[p]["opad"].as_str().unwrap())
            .bind(p)
            .execute(pool)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrations = false)]
async fn the_sql_face_replays_the_vectors(pool: PgPool) {
    let (_, st) = up(&pool).await;
    let v: Value = serde_json::from_str(&std::fs::read_to_string(VECTORS).unwrap()).unwrap();
    fixed_pads(&pool, &v).await;
    st.image_keys.reload().await.unwrap();
    let ring = st.image_keys.ring().await;
    for c in v["cases"].as_array().unwrap() {
        let sql: Option<String> = sqlx::query_scalar("SELECT image_url($1)")
            .bind(c["input"].as_str())
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(sql.as_deref(), c["expected"].as_str(), "{}", c["name"]);
        assert_eq!(ring.wrap_opt(c["input"].as_str()), sql, "{}", c["name"]);
    }
    let urls: Vec<String> =
        sqlx::query_scalar("SELECT unnest(image_urls(ARRAY['/api/images/media/1/fanart-1']))")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(urls, [ring.wrap("/api/images/media/1/fanart-1")]);
    for c in v["abs_ids"].as_array().unwrap() {
        assert_eq!(
            ring.abs_id(c["edition"].as_i64().unwrap() as i32),
            c["id"].as_str().unwrap()
        );
    }
}

#[sqlx::test(migrations = false)]
async fn the_migration_pads_are_a_standard_hmac_key(pool: PgPool) {
    let (_, st) = up(&pool).await;
    let rows: Vec<(String, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT purpose, ipad, opad FROM image_keys WHERE generation = 1 ORDER BY purpose",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        ["abs", "image"]
    );
    for (purpose, ipad, opad) in &rows {
        assert_eq!((ipad.len(), opad.len()), (64, 64), "{purpose}");
        assert!(
            ipad.iter().zip(opad).all(|(a, b)| a ^ b == 0x36 ^ 0x5c),
            "{purpose}"
        );
        assert!(ipad[32..].iter().all(|b| *b == 0x36) && opad[32..].iter().all(|b| *b == 0x5c));
        assert!(
            ipad[..32].iter().any(|b| *b != 0x36),
            "{purpose}: the secret is not zero"
        );
    }
    assert_ne!(rows[0].1, rows[1].1, "one secret per purpose");
    // The Rust ring reads the same pads, so both faces key alike.
    let sql: String = sqlx::query_scalar("SELECT image_url('/api/images/user/3?v=x')")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        st.image_keys.ring().await.wrap("/api/images/user/3?v=x"),
        sql
    );
}

#[sqlx::test(migrations = false)]
async fn a_keyed_url_serves_and_a_wrong_key_is_404(pool: PgPool) {
    let (app, st) = up(&pool).await;
    let id = 990_000_001;
    let target = Target::media(id, Variant::Poster);
    for size in [Size::Full, Size::Thumb] {
        let f = target.file(data_dir(), size);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, jpeg()).unwrap();
    }
    let ring = st.image_keys.ring().await;
    let keyed = ring.url(&target);
    assert!(
        keyed.starts_with(&format!("/api/images/media/{id}/poster/")),
        "{keyed}"
    );

    assert_eq!(status(&app, &keyed).await, 200);
    assert_eq!(status(&app, &format!("{keyed}?size=thumb")).await, 200);
    assert_eq!(status(&app, &format!("{keyed}?v=x&size=thumb")).await, 200);
    // keyless URLs are still served until the grace is enforced
    assert_eq!(
        status(&app, &format!("/api/images/media/{id}/poster")).await,
        200
    );

    let key = keyed.rsplit('/').next().unwrap();
    let other = ring.url(&Target::media(id + 1, Variant::Poster));
    let other_key = other.rsplit('/').next().unwrap();
    let base = format!("/api/images/media/{id}/poster");
    assert_eq!(status(&app, &format!("{base}/{other_key}")).await, 404);
    assert_eq!(status(&app, &format!("{base}/{key}A")).await, 404);
    assert_eq!(status(&app, &format!("{base}/{}", &key[..21])).await, 404);
    assert_eq!(
        status(&app, &format!("{base}/AAAAAAAAAAAAAAAAAAAAAA")).await,
        404
    );
    // the third segment of a person URL is a key, no longer an ignored variant
    assert_eq!(status(&app, "/api/images/person/5/zzz").await, 404);

    std::fs::remove_file(target.file(data_dir(), Size::Full)).ok();
    std::fs::remove_file(target.file(data_dir(), Size::Thumb)).ok();
}

#[sqlx::test(migrations = false)]
async fn a_check_refuses_a_keyed_value(pool: PgPool) {
    let (_, st) = up(&pool).await;
    let ring = st.image_keys.ring().await;
    let keyed = ring.wrap("/api/images/user/7");
    let insert = |url: String| {
        let pool = pool.clone();
        async move {
            sqlx::query(r#"INSERT INTO users (username, avatar) VALUES ('p' || $1, $1) ON CONFLICT DO NOTHING"#)
                .bind(url)
                .execute(&pool)
                .await
        }
    };
    assert!(insert(keyed).await.is_err());
    assert!(insert("/api/images/user/7".into()).await.is_ok());
    let any: bool = sqlx::query_scalar("SELECT image_any_keyed(ARRAY['/api/images/media/1/fanart-1', image_url('/api/images/media/1/fanart-1')])")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(any);
}

/// 30 000 calls, 200 grid pages of 50 cards with 3 images each (about 0.2 s locally; the bound leaves room for a loaded runner).
#[sqlx::test(migrations = false)]
async fn image_url_stays_inside_its_budget(pool: PgPool) {
    let _ = up(&pool).await;
    let start = std::time::Instant::now();
    let n: i64 = sqlx::query_scalar(
        r#"SELECT count(image_url('/api/images/media/' || g || '/poster?v=ab12')
                      || image_url('/api/images/person/' || g)
                      || image_url('https://image.example.org/t/p/original/' || g || '.jpg'))
             FROM generate_series(1, 10000) g"#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 10_000);
    assert!(
        start.elapsed() < std::time::Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
}

#[sqlx::test(migrations = false)]
async fn the_boot_repair_refills_a_truncated_table_and_keeps_existing_rows(pool: PgPool) {
    let _ = up(&pool).await;
    let pads = || {
        sqlx::query_as::<_, (String, Vec<u8>)>(
            "SELECT purpose, ipad FROM image_keys ORDER BY purpose",
        )
        .fetch_all(&pool)
    };
    let before = pads().await.unwrap();
    Keys::seed(&pool).await.unwrap();
    assert_eq!(pads().await.unwrap(), before, "an existing row is kept");

    sqlx::query("DELETE FROM image_keys")
        .execute(&pool)
        .await
        .unwrap();
    Keys::seed(&pool).await.unwrap();
    let after = pads().await.unwrap();
    assert_eq!(
        after.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        ["abs", "image"]
    );
    assert_ne!(after, before);

    // a purpose that rotated past generation 1 gets no second row
    sqlx::query("DELETE FROM image_keys WHERE purpose = 'image'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO image_keys (purpose, generation, ipad, opad) VALUES ('image', 2, repeat('a', 64)::bytea, repeat('b', 64)::bytea)")
        .execute(&pool)
        .await
        .unwrap();
    Keys::seed(&pool).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM image_keys WHERE purpose = 'image'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[sqlx::test(migrations = false)]
async fn abs_ids_round_trip_and_refuse_a_wrong_key(pool: PgPool) {
    let (_, st) = up(&pool).await;
    let ring = st.image_keys.ring().await;
    let id = ring.abs_id(812);
    assert!(id.starts_with("812-"));
    assert_eq!(ring.abs_edition(&id), Some(812));
    assert_eq!(ring.abs_edition("812"), None);
    assert_eq!(
        ring.abs_edition(&format!("813-{}", id.split_once('-').unwrap().1)),
        None
    );
    // the image key of the same entity never signs an abs id
    let image_key = ring.url(&Target::person(812));
    assert_eq!(
        ring.abs_edition(&format!("812-{}", image_key.rsplit('/').next().unwrap())),
        None
    );
}
