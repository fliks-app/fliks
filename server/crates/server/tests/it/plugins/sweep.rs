//! Core-driven acquisition (`plugins.md` rule 68) through two fixture providers.
use super::harness::*;
use fliks_domain::acl::Permissions;
use fliks_server::acquisition;
use fliks_server::acquisition::sweep::{Ask, Outcome, Pick, Scope};
use fliks_server::events::event::DownloadState;
use fliks_server::events::{Bus, DomainEvent, SseEvent};
use fliks_server::http::auth::{ApiAuthed, Authed, KeyAuthed};
use fliks_server::http::kinds::Kinds;
use fliks_server::plugins::runtime::HostConfig;
use fliks_server::plugins::runtime::fliks::plugin::types::{
    CandidatesQuery, Family, Target, UnitRef,
};
use serde_json::{Value, json};
use std::time::Duration;

const A: &str = "fliks.fixture";
/// The fixture's id with one byte changed: the component embeds its id, so the second copy is the same wasm patched in place.
const B: &str = "fliks.fixtur2";

fn patch(wasm: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let mut out = wasm.to_vec();
    for i in 0..out.len().saturating_sub(from.len()) {
        if out[i..].starts_with(from) {
            out[i..i + to.len()].copy_from_slice(to);
        }
    }
    out
}

async fn call(h: &H, id: &str, route: &str, q: &[(&str, &str)]) {
    let rt = h.st.plugins.rt(id).unwrap();
    let query = q.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
    let req = fliks_server::plugins::HttpRequest {
        method: "GET".into(),
        path: format!("/test/{route}"),
        query,
        body: vec![],
        principal: fliks_server::plugins::Principal::Delegated(1),
    };
    rt.http(req, false).await.unwrap();
}

/// The fixture's `/test/<route>` answer as JSON.
async fn call_ok(h: &H, id: &str, route: &str, q: &[(&str, &str)]) -> Value {
    let rt = h.st.plugins.rt(id).unwrap();
    let req = fliks_server::plugins::HttpRequest {
        method: "GET".into(),
        path: format!("/test/{route}"),
        query: q.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
        body: vec![],
        principal: fliks_server::plugins::Principal::Delegated(1),
    };
    serde_json::from_slice(&rt.http(req, false).await.unwrap().body).unwrap()
}

fn release(title: &str, rank: i64) -> Value {
    json!({"title": title, "downloadUrl": format!("http://x/{title}"), "rank": rank, "customFormatScore": 0,
           "allowed": true, "rejections": [], "sourceId": 1})
}

async fn offer(h: &H, id: &str, releases: Value) {
    h.set(&format!("plugin.{id}.releases"), &releases.to_string())
        .await;
}

async fn grabbed(h: &H, id: &str, media: i32) -> Option<Value> {
    let key = format!("plugin.{id}.grabbed.{media}");
    let v: Option<String> = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
        .bind(key)
        .fetch_optional(&h.st.db)
        .await
        .unwrap();
    v.map(|v| serde_json::from_str(&v).unwrap())
}

/// The fixture's `searched` setting: the items it was searched for, `-` for a work.
async fn searched(h: &H, id: &str) -> String {
    let key = format!("plugin.{id}.searched");
    sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
        .bind(key)
        .fetch_optional(&h.st.db)
        .await
        .unwrap()
        .unwrap_or_default()
}

/// The media-level search event of a media: outcome, found, eligible, rejections, nextAt.
async fn attempt(h: &H, media: i32) -> (String, i32, i32, Value, Option<String>) {
    let d: sqlx::types::Json<Value> = sqlx::query_scalar(
        r#"SELECT data FROM acquisition_events WHERE "mediaId" = $1 AND kind = 'search'
           ORDER BY "lastAt" DESC, id DESC LIMIT 1"#,
    )
    .bind(media)
    .fetch_one(&h.st.db)
    .await
    .unwrap();
    let d = d.0;
    (
        d["outcome"].as_str().unwrap().to_owned(),
        d["found"].as_i64().unwrap() as i32,
        d["eligible"].as_i64().unwrap() as i32,
        d["rejections"].clone(),
        d["nextAt"].as_str().map(str::to_owned),
    )
}

async fn forget(h: &H) {
    sqlx::query("DELETE FROM app_settings WHERE key LIKE 'plugin.%.grabbed.%'")
        .execute(&h.st.db)
        .await
        .unwrap();
    // A grab puts its media in flight until its plugin reports.
    for id in [A, B] {
        h.st.plugins.progress.retire(id);
    }
}

/// Holds off the scheduled sweep, which the first hour mark after boot runs over every target:
/// these tests count each search the provider sees.
fn hold_scheduled_sweep(h: &H) -> fliks_server::plugins::Claim {
    h.st.jobs
        .claim("AcquisitionSweep")
        .expect("no sweep running")
}

async fn target(h: &H, media: u32) -> Target {
    let today = chrono::Local::now().date_naive();
    let q = CandidatesQuery {
        kind: None,
        family: None,
        media_ids: Some(vec![media]),
        available_on: today.to_string(),
        limit: 10,
        cursor: None,
    };
    let mut page = acquisition::candidates(&h.st.db, q, today).await.unwrap();
    page.items.pop().expect("the media is a candidate")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_core_ranks_every_provider_and_grabs_at_the_best() {
    let Some((mut m, w)) = fixture() else { return };
    let Some(s) = Scratch::create("sweep").await else {
        return;
    };
    let h = harness(&s, "sweep", |_| {}).await;
    let _tick = hold_scheduled_sweep(&h);
    allow_unsigned(&h).await;
    m["routes"].as_array_mut().unwrap().extend([
        json!({"method": "GET", "path": "/search/:id", "policy": "read:Settings"}),
        json!({"method": "POST", "path": "/grab/:id", "policy": "read:Settings"}),
    ]);
    let pair = json!({"search": "/search/:id", "grab": "/grab/:id"});
    m["ui"]["releasePicker"] = json!({"movie": {"work": pair}});
    // The grab route doubles as `remove`: its body lands in `grabbed.:id`.
    m["acquisition"]["queueActions"] = json!({"remove": "/grab/:id"});
    let mut second: Value = serde_json::from_str(&m.to_string().replace(A, B)).unwrap();
    // The i18n namespace is the first plugin's.
    second["i18n"] = json!({});
    second["ui"]["contributions"] = json!([]);
    second["ui"]["configPages"] = json!([]);
    second["jobs"] = json!([]);
    let patched = patch(&w, A.as_bytes(), B.as_bytes());
    for (manifest, wasm) in [(&m, &w), (&second, &patched)] {
        let pack = pack(manifest, "0.1.0", wasm, None);
        let r = h.install(&pack).await;
        assert_eq!(r["status"], "active", "{r}");
    }
    for id in [A, B] {
        call(&h, id, "sources", &[("ids", "s"), ("kinds", "movie")]).await;
    }
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'Movies', '["movie"]');
           INSERT INTO library_folders ("libraryId", path) VALUES (1, '/nonexistent/m');
           INSERT INTO quality_profiles (id, name, cutoff, items) VALUES (1, 'P', 18, '[]') ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, family = EXCLUDED.family, cutoff = EXCLUDED.cutoff, items = EXCLUDED.items;
           INSERT INTO media (id, title, type, "libraryId", "folderName", year, monitored, status)
             VALUES (1, 'Big Buck Bunny', 'movie', 1, 'bbb', 2008, true, 'released'),
                    (2, 'Sintel', 'movie', 1, 'sintel', 2010, true, 'released');
           INSERT INTO wants ("mediaId", family, "qualityProfileId") VALUES (1, 'video', 1), (2, 'video', 1);"#,
    )
    .execute(&s.pool)
    .await
    .unwrap();

    // The best score wins whichever provider holds it.
    offer(&h, A, json!([release("a", 3)])).await;
    offer(&h, B, json!([release("b", 5)])).await;
    let t1 = target(&h, 1).await;
    assert_eq!(
        h.st.plugins.acquire(&t1, false).await,
        Outcome::Grabbed(B.into())
    );
    assert_eq!(grabbed(&h, B, 1).await.unwrap()["sourceTitle"], "b");
    assert!(grabbed(&h, A, 1).await.is_none());
    // The search is kept with what both providers answered; a grab leaves no next search.
    assert_eq!(
        attempt(&h, 1).await,
        ("grabbed".into(), 2, 2, json!([]), None)
    );

    // A tie goes to the first provider in order (by id until the admin orders them).
    forget(&h).await;
    offer(&h, B, json!([release("b", 3)])).await;
    assert_eq!(
        h.st.plugins.acquire(&t1, false).await,
        Outcome::Grabbed(B.into())
    );
    h.set("acquisition.providerOrder", &json!([A, B]).to_string())
        .await;
    until("the provider order", Duration::from_secs(10), async || {
        h.st.plugins.providers()[0] == A
    })
    .await;
    forget(&h).await;
    assert_eq!(
        h.st.plugins.acquire(&t1, false).await,
        Outcome::Grabbed(A.into())
    );

    // A release a provider would not grab (rejected) never wins.
    forget(&h).await;
    let mut rejected = release("rejected", 9);
    rejected["rejections"] = json!([{"code": "x"}]);
    offer(&h, B, json!([rejected])).await;
    assert_eq!(
        h.st.plugins.acquire(&t1, false).await,
        Outcome::Grabbed(A.into())
    );
    forget(&h).await;
    offer(&h, A, json!([])).await;
    assert_eq!(h.st.plugins.acquire(&t1, false).await, Outcome::NoRelease);

    // Nothing grabbed: the attempt counts every release and ranks the rejection codes.
    forget(&h).await;
    let mut big = release("big", 9);
    big["rejections"] = json!([{"code": "SIZE_TOO_HIGH"}, {"code": "MIN_SEEDERS"}]);
    let mut big2 = release("big2", 9);
    big2["rejections"] = json!([{"code": "SIZE_TOO_HIGH"}]);
    let mut blocked = release("blocked", 9);
    blocked["blocklisted"] = json!(true);
    offer(&h, A, json!([big, big2, blocked])).await;
    offer(&h, B, json!([])).await;
    assert_eq!(h.st.plugins.acquire(&t1, false).await, Outcome::NoRelease);
    let (outcome, found, eligible, rejections, next_at) = attempt(&h, 1).await;
    assert_eq!((outcome.as_str(), found, eligible), ("none", 3, 0));
    assert_eq!(
        rejections,
        json!([
            {"code": "SIZE_TOO_HIGH", "count": 2},
            {"code": "BLOCKLISTED", "count": 1},
            {"code": "MIN_SEEDERS", "count": 1},
        ])
    );
    assert!(next_at.is_some());

    // A media with a download in flight at any plugin is skipped.
    forget(&h).await;
    offer(&h, A, json!([release("a", 3)])).await;
    queue_set(&h, "other", 1, &["o"]).await;
    assert_eq!(
        h.st.plugins.acquire(&t1, false).await,
        Outcome::Skipped("in flight")
    );
    assert!(grabbed(&h, A, 1).await.is_none());
    queue_set(&h, "other", 1, &[]).await;

    // The HTTP command checks both permissions before any asynchronous dispatch.
    let role: i32 = sqlx::query_scalar(
        "INSERT INTO roles (name, permissions) VALUES ('replace-matrix', '[]') RETURNING id",
    )
    .fetch_one(&h.st.db)
    .await
    .unwrap();
    sqlx::query(r#"UPDATE users SET "roleId" = $1 WHERE username = 'user'"#)
        .bind(role)
        .execute(&h.st.db)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO library_user_access ("userId", "libraryId") SELECT id, 1 FROM users WHERE username = 'user'"#).execute(&h.st.db).await.unwrap();
    for permissions in [json!([]), json!(["media.grab"]), json!(["queue.manage"])] {
        sqlx::query("UPDATE roles SET permissions = $1 WHERE id = $2")
            .bind(permissions)
            .bind(role)
            .execute(&h.st.db)
            .await
            .unwrap();
        let (status, response) = h
            .call(
                "POST",
                "/api/media/1/grab-best",
                Some(&h.user),
                Some(json!({"replace": true, "family": "video"})),
            )
            .await;
        assert_eq!(status, 403, "{response}");
    }

    sqlx::query("UPDATE roles SET permissions = $1 WHERE id = $2")
        .bind(json!(["media.grab", "queue.manage"]))
        .bind(role)
        .execute(&h.st.db)
        .await
        .unwrap();
    sqlx::query(r#"DELETE FROM library_user_access WHERE "userId" = (SELECT id FROM users WHERE username = 'user')"#).execute(&h.st.db).await.unwrap();
    let (status, response) = h
        .call(
            "POST",
            "/api/media/1/grab-best",
            Some(&h.user),
            Some(json!({"replace": true, "family": "video"})),
        )
        .await;
    assert_eq!(status, 404, "{response}");
    sqlx::query(r#"INSERT INTO library_user_access ("userId", "libraryId") SELECT id, 1 FROM users WHERE username = 'user'"#).execute(&h.st.db).await.unwrap();

    // Legacy and exact-selector replacements never retire a transfer on an ambiguous success.
    for selector in [0, 1, 2, 3, 4, 5] {
        forget(&h).await;
        offer(&h, A, json!([release("a", 3)])).await;
        queue_set(&h, A, 1, &["old", "sibling"]).await;
        let old: i32 = sqlx::query_scalar(r#"SELECT id FROM acquisition_queue WHERE "mediaId" = 1 AND "ref" = 'old' AND "finishedAt" IS NULL"#)
            .fetch_one(&h.st.db).await.unwrap();
        let mut body = json!({"replace": true, "family": "video"});
        if selector != 0 {
            body["oldQueueId"] = json!(old);
        }
        if selector == 2 {
            sqlx::query("UPDATE acquisition_queue SET state = 'importing' WHERE id = $1")
                .bind(old)
                .execute(&h.st.db)
                .await
                .unwrap();
        }
        if selector == 3 {
            sqlx::query(r#"UPDATE acquisition_queue SET "itemIds" = ARRAY[999] WHERE id = $1"#)
                .bind(old)
                .execute(&h.st.db)
                .await
                .unwrap();
        }
        if selector == 4 {
            sqlx::query("UPDATE acquisition_queue SET season = 1 WHERE id = $1")
                .bind(old)
                .execute(&h.st.db)
                .await
                .unwrap();
        }
        if selector == 5 {
            sqlx::query(r#"UPDATE acquisition_queue SET "mediaId" = 2 WHERE id = $1"#)
                .bind(old)
                .execute(&h.st.db)
                .await
                .unwrap();
        }
        let mut rx = h.st.hub.subscribe();
        let (status, response) = h
            .call("POST", "/api/media/1/grab-best", Some(&h.user), Some(body))
            .await;
        assert_eq!(status, 202, "{response}");
        let event = tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                if let Bus::Sse(SseEvent::AcquisitionGrabBest { payload }) =
                    &*rx.recv().await.unwrap()
                {
                    break serde_json::to_value(payload).unwrap();
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(event["outcome"], "partial", "{event}");
        let detail: Value = serde_json::from_str(event["detail"].as_str().unwrap()).unwrap();
        assert_eq!(
            detail["retainedQueueId"],
            if selector == 1 {
                json!(old)
            } else {
                Value::Null
            }
        );
        assert_eq!(
            detail["reason"],
            if selector == 1 {
                "unverified_creation"
            } else {
                "no_exact_old_transfer"
            }
        );
        assert_eq!(attempt(&h, 1).await.0, "partial");
        assert!(grabbed(&h, A, 1).await.is_some());
        assert!(grabbed(&h, A, 0).await.is_none());
        let removed: Option<String> =
            sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
                .bind(format!("plugin.{A}.grabbed.:id"))
                .fetch_optional(&h.st.db)
                .await
                .unwrap();
        assert!(removed.is_none(), "no removal dispatched");
        let count: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM acquisition_queue WHERE "finishedAt" IS NULL AND "ref" IN ('old', 'sibling')"#)
            .fetch_one(&h.st.db).await.unwrap();
        assert_eq!(count, 2);
        queue_set(&h, A, 1, &[]).await;
        queue_set(&h, A, 2, &[]).await;
    }

    // The replacement details are a grabber's: another viewer's journal drops them.
    let partial_data = async |token: &str| -> Value {
        let (status, j) = h
            .call("GET", "/api/media/1/acquisition-journal", Some(token), None)
            .await;
        assert_eq!(status, 200, "{j}");
        let items = j["items"].as_array().unwrap();
        let partial = items.iter().find(|i| i["data"]["outcome"] == "partial");
        partial.expect("a partial search")["data"].clone()
    };
    assert!(partial_data(&h.admin).await["replacement"].is_object());
    let set_role = async |permissions: Value| {
        sqlx::query("UPDATE roles SET permissions = $1 WHERE id = $2")
            .bind(permissions)
            .bind(role)
            .execute(&h.st.db)
            .await
            .unwrap();
    };
    set_role(json!(["media.read"])).await;
    assert!(partial_data(&h.user).await.get("replacement").is_none());
    set_role(json!(["media.grab", "queue.manage"])).await;

    let mut untrusted = Ask::default();
    untrusted.replace = true;
    assert_eq!(
        h.st.plugins.acquire_with(&t1, &untrusted).await,
        Outcome::Error("authorization_changed".into())
    );

    // The caller is reloaded at dispatch: a lost grant, account, session or key ends the replace
    // before its search, nothing grabbed and the old row kept.
    let uid: i32 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'user'")
        .fetch_one(&h.st.db)
        .await
        .unwrap();
    let sid: i32 =
        sqlx::query_scalar(r#"INSERT INTO sessions ("userId") VALUES ($1) RETURNING id"#)
            .bind(uid)
            .fetch_one(&h.st.db)
            .await
            .unwrap();
    let user = async || {
        let mut a = Authed::load(&h.st.db, uid).await.unwrap().unwrap();
        a.session = Some(sid);
        ApiAuthed::User(Box::new(a))
    };
    let scopes = vec!["media.grab".to_owned(), "queue.manage".to_owned()];
    let key_id: i32 = sqlx::query_scalar(
        "INSERT INTO api_keys (name, hash, scopes) VALUES ('replace', 'replace-test', $1) RETURNING id",
    )
    .bind(json!(scopes))
    .fetch_one(&h.st.db)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO api_key_libraries ("apiKeyId", "libraryId") VALUES ($1, 1)"#)
        .bind(key_id)
        .execute(&h.st.db)
        .await
        .unwrap();
    let key = ApiAuthed::Key(KeyAuthed {
        id: key_id,
        perms: Permissions::for_key(&scopes),
        libraries: vec![1],
        kinds: Kinds::all(),
        lang: None,
    });
    let sql = async |q: &'static str, id: i32| {
        sqlx::query(q).bind(id).execute(&h.st.db).await.unwrap();
    };
    let open_old = async || -> i32 {
        sqlx::query_scalar(r#"SELECT id FROM acquisition_queue WHERE "mediaId" = 1 AND "ref" = 'old' AND "finishedAt" IS NULL"#)
            .fetch_one(&h.st.db)
            .await
            .unwrap()
    };
    for (by_key, lose, restore, id) in [
        (
            false,
            r#"UPDATE roles SET permissions = '["media.grab"]' WHERE id = $1"#,
            Some(
                r#"UPDATE roles SET permissions = '["media.grab", "queue.manage"]' WHERE id = $1"#,
            ),
            role,
        ),
        (
            false,
            "UPDATE users SET enabled = false WHERE id = $1",
            Some("UPDATE users SET enabled = true WHERE id = $1"),
            uid,
        ),
        (
            false,
            r#"UPDATE sessions SET "revokedAt" = now() WHERE id = $1"#,
            Some(r#"UPDATE sessions SET "revokedAt" = NULL WHERE id = $1"#),
            sid,
        ),
        (
            true,
            r#"UPDATE api_keys SET "expiresAt" = now() - interval '1 minute' WHERE id = $1"#,
            Some(r#"UPDATE api_keys SET "expiresAt" = NULL WHERE id = $1"#),
            key_id,
        ),
        (
            true,
            r#"DELETE FROM api_key_libraries WHERE "apiKeyId" = $1"#,
            Some(r#"INSERT INTO api_key_libraries ("apiKeyId", "libraryId") VALUES ($1, 1)"#),
            key_id,
        ),
        (true, "DELETE FROM api_keys WHERE id = $1", None, key_id),
    ] {
        forget(&h).await;
        offer(&h, A, json!([release("a", 3)])).await;
        queue_set(&h, A, 1, &["old"]).await;
        let old = open_old().await;
        let caller = if by_key { key.clone() } else { user().await };
        let mut ask = Ask::default();
        ask.manual = true;
        ask.replace = true;
        ask.authorize_replacement(&h.st, &caller, 1, Some(old))
            .await
            .unwrap();
        sql(lose, id).await;
        assert_eq!(
            h.st.plugins.acquire_with(&t1, &ask).await,
            Outcome::Error("authorization_changed".into()),
            "{lose}"
        );
        assert!(grabbed(&h, A, 1).await.is_none(), "{lose}");
        assert_eq!(open_old().await, old, "{lose}");
        if let Some(q) = restore {
            sql(q, id).await;
        }
        queue_set(&h, A, 1, &[]).await;
    }

    // A replaced row its provider can no longer remove is kept and named.
    forget(&h).await;
    offer(&h, A, json!([release("a", 3)])).await;
    queue_set(&h, "other", 1, &["old"]).await;
    let old = open_old().await;
    let mut ask = Ask::default();
    ask.manual = true;
    ask.replace = true;
    ask.authorize_replacement(&h.st, &user().await, 1, Some(old))
        .await
        .unwrap();
    assert_eq!(
        h.st.plugins.acquire_with(&t1, &ask).await,
        Outcome::Partial {
            provider: A.into(),
            retained: Some(old),
            reason: "old_transfer_changed".into(),
        }
    );
    assert!(grabbed(&h, A, 1).await.is_some());
    assert_eq!(open_old().await, old);
    queue_set(&h, "other", 1, &[]).await;
    queue_set(&h, A, 1, &[]).await;

    // A picked release is grabbed as is, without a search.
    forget(&h).await;
    offer(&h, A, json!([])).await;
    let mut pick = Ask::default();
    pick.manual = true;
    pick.pick = Some((A.into(), release("p", 1)));
    assert_eq!(
        h.st.plugins.acquire_with(&t1, &pick).await,
        Outcome::Grabbed(A.into())
    );
    assert_eq!(grabbed(&h, A, 1).await.unwrap()["sourceTitle"], "p");

    // Two sweeps of one media grab it once: the claim spans the in-flight check and the grab.
    forget(&h).await;
    offer(&h, A, json!([release("a", 3)])).await;
    let (x, y) = tokio::join!(
        h.st.plugins.acquire(&t1, false),
        h.st.plugins.acquire(&t1, true)
    );
    let mut got = [format!("{x:?}"), format!("{y:?}")];
    got.sort();
    assert_eq!(
        got,
        ["Grabbed(\"fliks.fixture\")", "Skipped(\"in flight\")"]
    );
    // The grab says how it was asked for.
    let body = grabbed(&h, A, 1).await.unwrap();
    assert!(matches!(body["method"].as_str(), Some("auto" | "manual")));
    forget(&h).await;

    // A request sweeps that media only.
    h.st.hub
        .emit_domain(DomainEvent::MediaAcquisitionRequested {
            media_ids: vec![2],
            reason: "t".into(),
        });
    until("the request's grab", Duration::from_secs(10), async || {
        grabbed(&h, A, 2).await.is_some()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(grabbed(&h, A, 1).await.is_none() && grabbed(&h, B, 1).await.is_none());

    // A plugin's `acquisition.request` ends in one grab; the asks of a media coalesce.
    forget(&h).await;
    offer(&h, A, json!([release("a", 3)])).await;
    offer(&h, B, json!([])).await;
    let ask = |extra: &[(&'static str, &'static str)]| {
        let mut q = vec![("media", "1")];
        q.extend_from_slice(extra);
        q
    };
    h.set(&format!("plugin.{A}.searched"), "").await;
    let r = call_ok(&h, A, "request", &ask(&[("repeat", "3")])).await;
    assert_eq!(r["ok"], Value::Null, "{r}");
    until("the request's grab", Duration::from_secs(10), async || {
        grabbed(&h, A, 1).await.is_some()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(grabbed(&h, A, 1).await.unwrap()["sourceTitle"], "a");
    assert_eq!(searched(&h, A).await, "-;", "one search for the three asks");

    // An ask for a family or a unit the media's target is not asks for nothing.
    forget(&h).await;
    for extra in [
        &[("family", "image")][..],
        &[("group", "1"), ("number", "2")],
    ] {
        call_ok(&h, A, "request", &ask(extra)).await;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(grabbed(&h, A, 1).await.is_none());
    call_ok(&h, A, "request", &ask(&[("family", "video")])).await;
    until(
        "the video ask's grab",
        Duration::from_secs(10),
        async || grabbed(&h, A, 1).await.is_some(),
    )
    .await;

    // An ask made while a sweep holds the claim searches nothing until it drops; the asks that
    // came meanwhile coalesce into one more pass. Nothing is offered, so no grab hides a pass.
    forget(&h).await;
    offer(&h, A, json!([])).await;
    h.set(&format!("plugin.{A}.searched"), "").await;
    let claim = h.st.plugins.sweeps.claims.lock(1).await;
    call_ok(&h, A, "request", &ask(&[])).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    for _ in 0..3 {
        call_ok(&h, A, "request", &ask(&[])).await;
    }
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(searched(&h, A).await, "", "no search under a held claim");
    drop(claim);
    until(
        "the held asks' passes",
        Duration::from_secs(10),
        async || searched(&h, A).await.len() >= 4,
    )
    .await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(
        searched(&h, A).await,
        "-;-;",
        "the asks during the claim make one pass"
    );

    // No asks, more than a page of them, or a fractional video unit (family named or not) are refused.
    for extra in [
        &[("repeat", "0")][..],
        &[("repeat", "201")],
        &[("family", "video"), ("group", "1"), ("number", "1.5")],
        &[("group", "1"), ("number", "1.5")],
    ] {
        let r = call_ok(&h, A, "request", &ask(extra)).await;
        assert_eq!(r["error"], "ERR_VALIDATION", "{r}");
    }

    h.finish().await;
    s.finish().await;
}

/// A series of three missing episodes behind one item-level provider.
async fn series(
    tag: &str,
    tune: impl Fn(&mut HostConfig) + Send + Sync + 'static,
) -> Option<(H, Scratch, Vec<i32>, fliks_server::plugins::Claim)> {
    let (mut m, w) = fixture()?;
    let s = Scratch::create(tag).await?;
    let h = harness(&s, tag, tune).await;
    let tick = hold_scheduled_sweep(&h);
    allow_unsigned(&h).await;
    m["routes"].as_array_mut().unwrap().extend([
        json!({"method": "GET", "path": "/search/:id/items/:itemId", "policy": "read:Settings"}),
        json!({"method": "POST", "path": "/grab/:id/items/:itemId", "policy": "read:Settings"}),
    ]);
    let pair = json!({"search": "/search/:id/items/:itemId", "grab": "/grab/:id/items/:itemId"});
    m["ui"]["releasePicker"] = json!({"series": {"item": pair}});
    let r = h.install(&pack(&m, "0.1.0", &w, None)).await;
    assert_eq!(r["status"], "active", "{r}");
    call(&h, A, "sources", &[("ids", "s"), ("kinds", "series")]).await;
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'Shows', '["series"]');
           INSERT INTO library_folders ("libraryId", path) VALUES (1, '/nonexistent/s');
           INSERT INTO quality_profiles (id, name, cutoff, items) VALUES (1, 'P', 18, '[]') ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, family = EXCLUDED.family, cutoff = EXCLUDED.cutoff, items = EXCLUDED.items;
           INSERT INTO media (id, title, type, "libraryId", "folderName", year, monitored, status)
             VALUES (3, 'Some Show', 'series', 1, 'show', 2008, true, 'released');
           INSERT INTO wants ("mediaId", family, "qualityProfileId") VALUES (3, 'video', 1);
           INSERT INTO editions ("mediaId", family) VALUES (3, 'video');
           INSERT INTO item_groups ("mediaId", "number", monitored) VALUES (3, 1, true);
           INSERT INTO items ("mediaId", "editionId", "groupId", "number", monitored, "airDate")
             SELECT 3, (SELECT id FROM editions WHERE "mediaId" = 3), (SELECT id FROM item_groups WHERE "mediaId" = 3), n, true, ('2020-01-0' || n)::date
             FROM generate_series(1, 3) n;"#,
    )
    .execute(&s.pool)
    .await
    .unwrap();
    let items = sqlx::query_scalar(r#"SELECT id FROM items WHERE "mediaId" = 3 ORDER BY "number""#)
        .fetch_all(&s.pool)
        .await
        .unwrap();
    Some((h, s, items, tick))
}

async fn item_grabbed(h: &H, media: i32, item: i32) -> bool {
    grabbed(h, A, media).await.is_none() && {
        let key = format!("plugin.{A}.grabbed.{media}.{item}");
        sqlx::query_scalar::<_, String>("SELECT value FROM app_settings WHERE key = $1")
            .bind(key)
            .fetch_optional(&h.st.db)
            .await
            .unwrap()
            .is_some()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_unit_ask_searches_and_grabs_only_that_episode() {
    let Some((h, s, items, _tick)) = series("sweep_unit", |_| {}).await else {
        return;
    };
    offer(&h, A, json!([release("a", 3)])).await;
    let r = call_ok(
        &h,
        A,
        "request",
        &[("media", "3"), ("group", "1"), ("number", "2")],
    )
    .await;
    assert_eq!(r["ok"], Value::Null, "{r}");
    until("the episode's grab", Duration::from_secs(10), async || {
        item_grabbed(&h, 3, items[1]).await
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(searched(&h, A).await, format!("{};", items[1]));
    assert!(!item_grabbed(&h, 3, items[0]).await && !item_grabbed(&h, 3, items[2]).await);
    h.finish().await;
    s.finish().await;
}

/// A provider cooling answers 503: the target is asked again at the instant, and only that target.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cooling_unit_ask_is_asked_again_for_its_own_target() {
    let Some((h, s, items, _tick)) = series("sweep_cooling", |_| {}).await else {
        return;
    };
    offer(&h, A, json!([release("a", 3)])).await;
    let at = chrono::Utc::now() + chrono::Duration::seconds(2);
    h.set(&format!("plugin.{A}.cooling"), &at.to_rfc3339())
        .await;
    call_ok(
        &h,
        A,
        "request",
        &[("media", "3"), ("group", "1"), ("number", "2")],
    )
    .await;
    until("the first search", Duration::from_secs(10), async || {
        !searched(&h, A).await.is_empty()
    })
    .await;
    h.set(&format!("plugin.{A}.cooling"), "").await;
    until("the episode's grab", Duration::from_secs(15), async || {
        item_grabbed(&h, 3, items[1]).await
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let two = format!("{0};{0};", items[1]);
    assert_eq!(searched(&h, A).await, two, "the wake keeps its scope");
    h.finish().await;
    s.finish().await;
}

/// A busy provider: the retry asks for the episode again, never the media's other targets.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_busy_unit_ask_is_retried_for_its_own_target() {
    // One instance and no queue: a search while another call runs finds the provider busy.
    let Some((h, s, items, _tick)) = series("sweep_busy", |c| {
        c.http_max = 1;
        c.http_queue = 0;
    })
    .await
    else {
        return;
    };
    offer(&h, A, json!([release("a", 3)])).await;
    let rt = h.st.plugins.rt(A).unwrap();
    let held = rt.clone();
    let spin = tokio::spawn(async move {
        let req = fliks_server::plugins::HttpRequest {
            method: "GET".into(),
            path: "/test/spin".into(),
            query: vec![("s".into(), "10".into())],
            body: vec![],
            principal: fliks_server::plugins::Principal::Delegated(1),
        };
        held.http(req, false).await
    });
    until("the spin running", Duration::from_secs(10), async || {
        rt.http.free() == 0
    })
    .await;
    let ep2 = UnitRef {
        group: Some(1),
        number: Some(2.0),
        end_number: None,
        label: None,
        absolute: None,
    };
    let pick = Pick::of(Family::Video, None, Some(&ep2)).unwrap();
    h.st.plugins
        .request_scoped(&h.st, vec![(3, Scope::Only(vec![pick]))]);
    spin.await.unwrap().unwrap();
    assert_eq!(
        searched(&h, A).await,
        "",
        "the busy search never reached the provider"
    );
    until("the retry's grab", Duration::from_secs(60), async || {
        item_grabbed(&h, 3, items[1]).await
    })
    .await;
    assert_eq!(searched(&h, A).await, format!("{};", items[1]));
    assert!(!item_grabbed(&h, 3, items[0]).await && !item_grabbed(&h, 3, items[2]).await);
    h.finish().await;
    s.finish().await;
}

/// Whether the drained `download.progress` events list a searching entry, and the last one's searching count.
fn searching_seen(rx: &mut tokio::sync::broadcast::Receiver<std::sync::Arc<Bus>>) -> (bool, usize) {
    let (mut seen, mut last) = (false, 0);
    while let Ok(bus) = rx.try_recv() {
        if let Bus::Sse(SseEvent::DownloadProgress { downloads, .. }) = &*bus {
            let n = downloads
                .iter()
                .filter(|d| d.state == DownloadState::Searching)
                .count();
            seen |= n > 0;
            last = n;
        }
    }
    (seen, last)
}

/// The searching entry shows while a target is searched and clears when the run ends, whatever its outcome.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_search_shows_as_searching_and_clears_on_success_nothing_found_skip_and_cooling() {
    let Some((h, s, _, _)) = series("sweep_searching", |_| {}).await else {
        return;
    };
    let tg = target(&h, 3).await;
    let mut rx = h.st.hub.subscribe();
    let settle = || tokio::time::sleep(Duration::from_millis(300));

    // Nothing found.
    offer(&h, A, json!([])).await;
    assert_eq!(h.st.plugins.acquire(&tg, false).await, Outcome::NoRelease);
    settle().await;
    assert_eq!(searching_seen(&mut rx), (true, 0));
    assert!(h.st.plugins.searching.media_ids().is_empty());

    // A provider cooling.
    let at = chrono::Utc::now() + chrono::Duration::hours(2);
    h.set(&format!("plugin.{A}.cooling"), &at.to_rfc3339())
        .await;
    assert!(matches!(
        h.st.plugins.acquire(&tg, false).await,
        Outcome::Cooling(_)
    ));
    settle().await;
    assert_eq!(searching_seen(&mut rx), (true, 0));
    h.set(&format!("plugin.{A}.cooling"), "").await;

    // A grab.
    offer(&h, A, json!([release("a", 3)])).await;
    assert!(matches!(
        h.st.plugins.acquire(&tg, false).await,
        Outcome::Grabbed(_)
    ));
    settle().await;
    assert_eq!(searching_seen(&mut rx), (true, 0));

    // A target with no want is skipped before it searches, and shows nothing.
    let mut unwanted = target(&h, 3).await;
    unwanted.want = None;
    assert!(matches!(
        h.st.plugins.acquire(&unwanted, false).await,
        Outcome::Skipped(_)
    ));
    settle().await;
    assert_eq!(searching_seen(&mut rx), (false, 0));
    assert!(h.st.plugins.searching.media_ids().is_empty());
    h.finish().await;
    s.finish().await;
}
