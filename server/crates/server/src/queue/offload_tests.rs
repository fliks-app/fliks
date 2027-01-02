use super::*;
use crate::{
    config::Config,
    engine::testkit::{FEATURES, Fake, hello_body, status},
    queue::{routes::worker_router, tokens},
};
use axum::{
    body::Body,
    http::{Method, Request},
    response::Response,
};
use fliks_engine_core::api::{FingerprintWindow, MediaRef};
use sqlx::PgPool;
use tower::ServiceExt;

/// The engine version [`hello_body`] announces.
const VERSION: &str = "0.2.0";

struct World {
    st: AppState,
    fake: Fake,
    token: String,
    key: String,
    dir: std::path::PathBuf,
    file: u32,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl World {
    fn request(&self, kind: JobKind) -> JobRequest {
        JobRequest {
            kind,
            media: MediaRef {
                media_file_id: self.file,
                path: self.dir.join("a.mkv").to_string_lossy().into_owned(),
            },
            priority: None,
            force: false,
        }
    }

    fn sprite(&self) -> JobRequest {
        self.request(
            serde_json::from_value(json!({"type": "Sprite", "info":
                {"video": [], "audio": [], "subtitles": [], "durationSeconds": 60.0}}))
            .unwrap(),
        )
    }

    fn fingerprint(&self) -> JobRequest {
        self.request(JobKind::Fingerprint {
            window: FingerprintWindow::Head,
            max_lookup_minutes: None,
        })
    }

    async fn call(
        &self,
        method: Method,
        uri: &str,
        headers: &[(&str, &str)],
        body: Body,
    ) -> Response {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {}", self.token))
            .header("content-type", "application/json");
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        worker_router()
            .with_state(self.st.clone())
            .oneshot(req.body(body).unwrap())
            .await
            .unwrap()
    }

    async fn post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        let res = self
            .call(Method::POST, uri, &[], Body::from(body.to_string()))
            .await;
        let code = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        // A 204 and a bare 409 have no body.
        let body = (!bytes.is_empty()).then(|| serde_json::from_slice(&bytes).unwrap());
        (code, body.unwrap_or_default())
    }

    async fn lease(&self) -> Value {
        let (code, job) = self
            .post(
                "/engine/jobs/lease",
                json!({"workerId": "w", "deviceId": "cpu"}),
            )
            .await;
        assert_eq!(code, StatusCode::OK);
        job
    }

    async fn result(&self, job: &Value, extra: Value) -> StatusCode {
        let mut body =
            json!({"workerId": "w", "attempt": job["attempt"], "ok": true, "outSize": 0});
        for (k, v) in extra.as_object().unwrap() {
            body[k] = v.clone();
        }
        self.post(&format!("/engine/jobs/{}/result", job["id"]), body)
            .await
            .0
    }

    async fn rows(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM tasks WHERE kind = 'analysis'")
            .fetch_one(&self.st.db)
            .await
            .unwrap()
    }
}

async fn world(pool: &PgPool, features: &[&str]) -> World {
    crate::db::migrate(pool).await.unwrap();
    let file: i32 = {
        sqlx::raw_sql(
            r#"INSERT INTO libraries (id, name) VALUES (1, 'L');
               INSERT INTO library_folders (id, "libraryId", path) VALUES (1, 1, '/m');
               INSERT INTO media (id, title, type) VALUES (1, 'M', 'movie')"#,
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query_scalar(
            r#"INSERT INTO media_files ("mediaId", "folderId", "relativePath", size, quality)
               VALUES (1, 1, 'a.mkv', 1, 'x') RETURNING id"#,
        )
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let fake = Fake::start().await;
    fake.hello(Some(hello_body(&FEATURES, "x")));
    let sprite = format!("/v1/sprites/{file}");
    fake.script("GET", &sprite, vec![status(404)]);
    fake.script("PUT", &sprite, vec![status(204)]);
    let env = [
        ("FLIKS_ENGINE_URL", fake.url.clone()),
        ("FLIKS_ENGINE_TOKEN", "tok".into()),
    ];
    let cfg = Config::from_lookup(|k| env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone()));
    let st = AppState::new(pool.clone(), cfg, "0123456789abcdef0123456789abcdef");
    st.engine.start_with(Some(pool.clone()), 4849).await;
    let (row, token) = tokens::create(pool, "w").await.unwrap();
    let key = format!("t{}:w", row.id);
    let mut features: Vec<String> = features.iter().map(|f| (*f).to_owned()).collect();
    features.push(routes::RELATIVE_INPUT.into());
    st.queue.register(
        key.clone(),
        Worker {
            principal: Principal::Token(row.id),
            engine_version: VERSION.into(),
            devices: vec![
                serde_json::from_value(json!({"id": "cpu", "encoders": [], "decoders": [],
                    "maxJobs": 1, "pause": "suspend"}))
                .unwrap(),
            ],
            features,
        },
    );
    let dir = std::env::temp_dir().join(format!("fliks-offload-{}", crate::config::random_hex(6)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.mkv"), b"film").unwrap();
    World {
        st,
        fake,
        token,
        key,
        dir,
        file: file as u32,
    }
}

#[sqlx::test(migrations = false)]
async fn a_sprite_made_by_a_worker_is_handed_to_the_main_engine(pool: PgPool) {
    let w = world(&pool, &["sprite"]).await;
    let sheet = b"jpeg";
    let meta =
        json!({"interval": 10, "columns": 10, "thumbWidth": 160, "thumbHeight": 90, "count": 6});
    let req = w.sprite();
    let (made, ()) = tokio::join!(on_worker(&w.st, &req, None, None), async {
        let job = w.lease().await;
        assert_eq!(job["kind"]["type"], "Sprite");
        assert_eq!(
            job["inputUrl"],
            format!("/api/stream/{}?download=1", w.file)
        );
        let uri = format!("/engine/jobs/{}/output?name=sprite", job["id"]);
        let headers = [
            ("upload-offset", "0"),
            ("x-fliks-attempt", "1"),
            ("x-fliks-worker-id", "w"),
            ("upload-complete", "?1"),
        ];
        let put = w
            .call(Method::PUT, &uri, &headers, Body::from(sheet.to_vec()))
            .await;
        assert_eq!(put.status(), StatusCode::OK);
        let code = w
            .result(
                &job,
                json!({"outSize": sheet.len(), "outSha256": crate::hex(&Sha256::digest(sheet)),
                "analysis": {"type": "Sprite", "sprite": meta}}),
            )
            .await;
        assert_eq!(code, StatusCode::OK);
    });
    assert!(matches!(made, Some(JobResult::Sprite { sprite }) if sprite.count == 6));
    let put = w.fake.seen("PUT", &format!("/v1/sprites/{}", w.file));
    assert_eq!((put.len(), &put[0].body["sprite"]), (1, &meta));
    let staged = put[0].body["path"].as_str().unwrap();
    assert!(!Path::new(staged).exists(), "the upload is removed");
    assert!(w.fake.seen("POST", "/v1/jobs").is_empty());
    assert_eq!(w.rows().await, 0);
    let facts: i64 = sqlx::query_scalar("SELECT count(*) FROM karaoke_steps")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(facts, 0);
}

#[sqlx::test(migrations = false)]
async fn a_failed_analysis_goes_back_to_the_main_engine_and_rests_its_worker(pool: PgPool) {
    let w = world(&pool, &["fingerprint"]).await;
    let req = w.fingerprint();
    let (made, ()) = tokio::join!(on_worker(&w.st, &req, None, None), async {
        let job = w.lease().await;
        let error = json!({"class": "engine", "message": "fpcalc failed"});
        let code = w.result(&job, json!({"ok": false, "error": error})).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(w.result(&job, json!({})).await, StatusCode::CONFLICT);
    });
    assert!(made.is_none());
    assert_eq!(w.rows().await, 0, "no failed row in the history");
    assert!(w.st.queue.analysis_resting(&w.key));
    assert!(!w.st.queue.blocked(&w.key), "it still optimizes");
    assert!(enqueue(&w.st, &req).await.unwrap().is_none());
}

#[sqlx::test(migrations = false)]
async fn a_result_for_a_file_replaced_meanwhile_is_dropped(pool: PgPool) {
    let w = world(&pool, &["fingerprint"]).await;
    let req = w.fingerprint();
    let (made, ()) = tokio::join!(on_worker(&w.st, &req, None, None), async {
        let job = w.lease().await;
        std::fs::write(w.dir.join("a.mkv"), b"another film").unwrap();
        let print =
            json!({"type": "Fingerprint", "fingerprint": {"durationSeconds": 1.0, "hashes": [1]}});
        w.result(&job, json!({"analysis": print})).await;
    });
    assert!(made.is_none());
    assert!(!w.st.queue.analysis_resting(&w.key));
}

#[sqlx::test(migrations = false)]
async fn a_job_no_worker_takes_is_withdrawn(pool: PgPool) {
    let w = world(&pool, &["fingerprint"]).await;
    let req = w.fingerprint();
    let (made, ()) = tokio::join!(on_worker(&w.st, &req, None, None), async {
        // The only slot is promised: a second job stays on the main engine.
        while w.rows().await == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let mut other = w.fingerprint();
        other.kind = JobKind::Fingerprint {
            window: FingerprintWindow::Head,
            max_lookup_minutes: Some(3.0),
        };
        assert!(enqueue(&w.st, &other).await.unwrap().is_none());
    });
    assert!(made.is_none());
    for _ in 0..100 {
        if w.rows().await == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the job is still queued");
}

#[sqlx::test(migrations = false)]
async fn a_job_its_worker_holds_for_a_playback_comes_back(pool: PgPool) {
    let w = world(&pool, &["fingerprint"]).await;
    let req = w.fingerprint();
    let (made, ()) = tokio::join!(on_worker(&w.st, &req, None, None), async {
        let job = w.lease().await;
        let beat = json!({"workerId": "w", "attempt": 1, "progress": 0.5, "paused": true,
            "pauseReason": "session"});
        let uri = format!("/engine/jobs/{}/heartbeat", job["id"]);
        assert_eq!(w.post(&uri, beat).await.0, StatusCode::OK);
    });
    assert!(made.is_none());
}

#[sqlx::test(migrations = false)]
async fn a_lost_job_is_not_leased_again(pool: PgPool) {
    let w = world(&pool, &["fingerprint"]).await;
    let job = enqueue(&w.st, &w.fingerprint()).await.unwrap().unwrap();
    let types = ["Fingerprint".to_owned()];
    let want = store::Want {
        key: &w.key,
        device: store::CPU_DEVICE,
        hw: &[],
        sw: &[],
        fallback: &[],
        path_fallback: &[],
        max_jobs: 1,
        encodes: true,
        local: false,
        karaoke: false,
        analysis: &types,
    };
    assert!(store::take(&pool, &want).await.unwrap().is_some());
    assert!(store::release(&pool, job.task_id).await.unwrap());
    assert!(store::take(&pool, &want).await.unwrap().is_none());
}

#[sqlx::test(migrations = false)]
async fn a_resumed_task_joins_its_job_before_the_worker_says_hello(pool: PgPool) {
    let w = world(&pool, &["sprite"]).await;
    let first = enqueue(&w.st, &w.sprite()).await.unwrap().unwrap();
    w.lease().await;
    let id: i32 = w.key[1..].split(':').next().unwrap().parse().unwrap();
    w.st.queue.drop_token(id);
    let again = enqueue(&w.st, &w.sprite()).await.unwrap().unwrap();
    assert_eq!((again.joined, again.job_id), (true, first.job_id));
}

#[sqlx::test(migrations = false)]
async fn a_sprite_upload_is_capped_as_a_picture(pool: PgPool) {
    let w = world(&pool, &["sprite"]).await;
    enqueue(&w.st, &w.sprite()).await.unwrap().unwrap();
    let job = w.lease().await;
    sqlx::query(r#"UPDATE worker_jobs SET "inSize" = 1000000000"#)
        .execute(&pool)
        .await
        .unwrap();
    let uri = format!("/engine/jobs/{}/output?name=sprite", job["id"]);
    let headers = [
        ("upload-offset", "67108864"),
        ("x-fliks-attempt", "1"),
        ("x-fliks-worker-id", "w"),
    ];
    let put = w.call(Method::PUT, &uri, &headers, Body::from("x")).await;
    assert_eq!(put.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[sqlx::test(migrations = false)]
async fn a_stopped_task_takes_its_job_back_from_the_worker(pool: PgPool) {
    let w = world(&pool, &["fingerprint"]).await;
    let req = w.fingerprint();
    let job = tokio::select! {
        _ = on_worker(&w.st, &req, None, None) => panic!("nothing was made"),
        job = w.lease() => job,
    };
    let beat = json!({"workerId": "w", "attempt": 1, "progress": 0.5, "paused": false});
    let uri = format!("/engine/jobs/{}/heartbeat", job["id"]);
    for _ in 0..100 {
        match w.post(&uri, beat.clone()).await.0 {
            StatusCode::CONFLICT => return,
            code => assert_eq!(code, StatusCode::OK),
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the worker still holds the job");
}

#[sqlx::test(migrations = false)]
async fn a_worker_is_offered_only_what_it_announces(pool: PgPool) {
    let w = world(&pool, &["sprite"]).await;
    assert!(enqueue(&w.st, &w.fingerprint()).await.unwrap().is_none());
    // A sheet the main engine already holds is answered there.
    let sprite = format!("/v1/sprites/{}", w.file);
    w.fake.script("GET", &sprite, vec![status(200)]);
    assert!(enqueue(&w.st, &w.sprite()).await.unwrap().is_none());
    let mut forced = w.sprite();
    forced.force = true;
    let first = enqueue(&w.st, &forced).await.unwrap().unwrap();
    let again = enqueue(&w.st, &forced).await.unwrap().unwrap();
    assert!(again.joined && again.job_id == first.job_id);
}
