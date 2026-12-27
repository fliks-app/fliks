//! Core-driven acquisition (`plugins.md` rule 68) through two fixture providers.
use super::harness::*;
use fliks_server::acquisition;
use fliks_server::acquisition::sweep::{Ask, Outcome, Pick, Scope};
use fliks_server::events::event::DownloadState;
use fliks_server::events::{Bus, DomainEvent, SseEvent};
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
async fn hold_scheduled_sweep(h: &H) {
    h.set("scheduler.AcquisitionSweep.enabled", "false").await;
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
    hold_scheduled_sweep(&h).await;
    allow_unsigned(&h).await;
    m["routes"].as_array_mut().unwrap().extend([
        json!({"method": "GET", "path": "/search/:id", "policy": "read:Settings"}),
        json!({"method": "POST", "path": "/grab/:id", "policy": "read:Settings"}),
    ]);
    let pair = json!({"search": "/search/:id", "grab": "/grab/:id"});
    m["ui"]["releasePicker"] = json!({"movie": {"work": pair}});
    let mut second: Value = serde_json::from_str(&m.to_string().replace(A, B)).unwrap();
    // The i18n namespace is the first plugin's.
    second["i18n"] = json!({});
    second["ui"]["contributions"] = json!([]);
    second["ui"]["configPages"] = json!([]);
    second["jobs"] = json!([]);
    second["acquisition"]["delivery"] = json!("direct");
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

    // A picked release is grabbed as is, without a search.
    forget(&h).await;
    offer(&h, A, json!([])).await;
    let pick = Ask {
        manual: true,
        replace: None,
        pick: Some((A.into(), release("p", 1))),
        ..Default::default()
    };
    assert_eq!(
        h.st.plugins.acquire_with(&t1, &pick).await,
        Outcome::Grabbed(A.into())
    );
    assert_eq!(grabbed(&h, A, 1).await.unwrap()["sourceTitle"], "p");

    // A fast ask settles for the direct provider before searching the others, and falls back to them.
    forget(&h).await;
    sqlx::query("DELETE FROM app_settings WHERE key LIKE 'plugin.%.searched'")
        .execute(&h.st.db)
        .await
        .unwrap();
    offer(&h, A, json!([release("a", 9)])).await;
    offer(&h, B, json!([release("b", 1)])).await;
    let fast = Ask {
        fast: true,
        ..Default::default()
    };
    assert_eq!(
        h.st.plugins.acquire_with(&t1, &fast).await,
        Outcome::Grabbed(B.into())
    );
    assert_eq!(searched(&h, A).await, "");
    forget(&h).await;
    offer(&h, B, json!([])).await;
    assert_eq!(
        h.st.plugins.acquire_with(&t1, &fast).await,
        Outcome::Grabbed(A.into())
    );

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
) -> Option<(H, Scratch, Vec<i32>)> {
    let (mut m, w) = fixture()?;
    let s = Scratch::create(tag).await?;
    let h = harness(&s, tag, tune).await;
    hold_scheduled_sweep(&h).await;
    allow_unsigned(&h).await;
    m["routes"].as_array_mut().unwrap().extend([
        json!({"method": "GET", "path": "/search/:id/items/:itemId", "policy": "read:Settings"}),
        json!({"method": "POST", "path": "/grab/:id/items/:itemId", "policy": "read:Settings"}),
        json!({"method": "POST", "path": "/qaction/remove", "policy": "read:Settings"}),
    ]);
    let pair = json!({"search": "/search/:id/items/:itemId", "grab": "/grab/:id/items/:itemId"});
    m["ui"]["releasePicker"] = json!({"series": {"item": pair}});
    m["acquisition"]["queueActions"] = json!({"remove": "/qaction/remove"});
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
    Some((h, s, items))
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
    let Some((h, s, items)) = series("sweep_unit", |_| {}).await else {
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

/// A setting of the fixture, as JSON.
async fn setting(h: &H, key: &str) -> Option<Value> {
    let v: Option<String> = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
        .bind(format!("plugin.{A}.{key}"))
        .fetch_optional(&h.st.db)
        .await
        .unwrap();
    v.map(|v| serde_json::from_str(&v).unwrap())
}

/// A replacing grab (`plugins.md` rule 68) removes the row it names, once, on proof of another transfer.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_replace_removes_only_the_row_it_names() {
    let Some((h, s, items)) = series("sweep_replace", |_| {}).await else {
        return;
    };
    let sql = async |q: &'static str| {
        sqlx::raw_sql(q).execute(&h.st.db).await.unwrap();
    };
    // The episode's row comes first: removing every row of the unit would end on another ref.
    let snapshot = async || {
        queue_set(&h, A, 3, &["ep2", "pack", "ep3"]).await;
        sql(r#"UPDATE acquisition_queue SET season = 1, episode = CASE "ref" WHEN 'ep2' THEN 2 WHEN 'ep3' THEN 3 END"#).await;
    };
    snapshot().await;
    let old: i32 = sqlx::query_scalar(r#"SELECT id FROM acquisition_queue WHERE "ref" = 'ep2'"#)
        .fetch_one(&h.st.db)
        .await
        .unwrap();
    let item = items[1] as u32;
    let ep2 = acquisition::context(&h.st, 3, None, None, None, Some(item))
        .await
        .unwrap()
        .unwrap();
    let ask = Ask {
        manual: true,
        replace: Some(old),
        pick: None,
        ..Default::default()
    };
    // One replacing grab whose answer carries `answer` as its `ref`, and the removal it led to.
    let grab = async |answer: &str| {
        forget(&h).await;
        sql("DELETE FROM app_settings WHERE key LIKE 'plugin.%.qaction.remove'").await;
        offer(&h, A, json!([release("a", 3)])).await;
        h.set(&format!("plugin.{A}.ref"), answer).await;
        let out = h.st.plugins.acquire_with(&ep2, &ask).await;
        (out, setting(&h, "qaction.remove").await)
    };
    let kept = (Outcome::Kept(A.into()), None);

    // No proof of another transfer: the answer names none, or the row's own.
    assert_eq!(grab("").await, kept);
    assert_eq!(grab("ep2").await, kept);
    let body = setting(&h, &format!("grabbed.3.{item}")).await.unwrap();
    assert_eq!(body["replace"], true, "{body}");
    // An importing row keeps its files.
    sql("UPDATE acquisition_queue SET state = 'importing' WHERE \"ref\" = 'ep2'").await;
    assert_eq!(grab("new").await, kept);
    // A removal its provider fails is told.
    sql("UPDATE acquisition_queue SET state = 'active' WHERE \"ref\" = 'ep2'").await;
    h.set(&format!("plugin.{A}.qfail"), "1").await;
    assert_eq!(grab("new").await, kept);
    h.set(&format!("plugin.{A}.qfail"), "").await;

    // Another transfer: the named row goes; the season pack and the sibling episode stay.
    let removed = Some(json!({"ref": "ep2"}));
    assert_eq!(
        grab("new").await,
        (Outcome::Grabbed(A.into()), removed.clone())
    );
    // Its provider is asked once, until its next snapshot.
    assert_eq!(grab("new").await, (Outcome::Grabbed(A.into()), None));
    snapshot().await;
    assert_eq!(grab("new").await, (Outcome::Grabbed(A.into()), removed));

    // Over HTTP the row is refused before the 202, as its removal would be.
    snapshot().await;
    forget(&h).await;
    sql(r#"INSERT INTO library_user_access ("libraryId", "userId") SELECT 1, id FROM users WHERE username = 'user';
           INSERT INTO media (id, title, type, "libraryId", "folderName", year, monitored, status)
             VALUES (4, 'Other Show', 'series', 1, 'other', 2009, true, 'released')"#)
    .await;
    let role = |perms: &str| {
        let q = format!(
            r#"WITH r AS (INSERT INTO roles (name, permissions) VALUES ('r' || nextval('roles_id_seq'), '{perms}') RETURNING id)
               UPDATE users SET "roleId" = (SELECT id FROM r) WHERE username = 'user'"#
        );
        sqlx::query(sqlx::AssertSqlSafe(q)).execute(&h.st.db)
    };
    let post = async |token: &str, media: i32, row: Value| {
        let body = json!({"itemId": item, "family": "video", "replaceQueueId": row});
        let uri = format!("/api/media/{media}/grab-best");
        h.call("POST", &uri, Some(token), Some(body)).await
    };
    role(r#"["media.grab"]"#).await.unwrap();
    assert_eq!(post(&h.user, 3, json!(old)).await.0, 403);
    role(r#"["media.grab","queue.manage"]"#).await.unwrap();
    assert_eq!(post(&h.user, 3, json!("ep2")).await.0, 400);
    assert_eq!(post(&h.user, 3, json!(old + 1000)).await.0, 404);
    let other = post(&h.user, 4, json!(old)).await;
    assert_eq!(
        (other.0, &other.1["message"]),
        (404, &json!("Queue entry not found"))
    );
    sql("UPDATE acquisition_queue SET state = 'importing' WHERE \"ref\" = 'ep2'").await;
    assert_eq!(post(&h.user, 3, json!(old)).await.0, 409);
    sql("UPDATE acquisition_queue SET state = 'active' WHERE \"ref\" = 'ep2'").await;
    assert!(setting(&h, &format!("grabbed.3.{item}")).await.is_none());

    // A row that stays is the call's outcome.
    offer(&h, A, json!([release("a", 3)])).await;
    h.set(&format!("plugin.{A}.ref"), "").await;
    let mut rx = h.st.hub.subscribe();
    assert_eq!(post(&h.user, 3, json!(old)).await.0, 202);
    let outcome = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Bus::Sse(SseEvent::AcquisitionGrabBest { payload }) = &*rx.recv().await.unwrap()
            {
                break payload.outcome.clone();
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(outcome, "kept");
    h.finish().await;
    s.finish().await;
}

/// Blocklisting a transfer lists the search for another release before the row goes, and searches its unit once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_blocklisted_transfer_turns_into_a_search_with_no_gap() {
    let Some((h, s, items)) = series("sweep_again", |_| {}).await else {
        return;
    };
    queue_set(&h, A, 3, &["ep2"]).await;
    sqlx::raw_sql("UPDATE acquisition_queue SET season = 1, episode = 2")
        .execute(&h.st.db)
        .await
        .unwrap();
    let row: i32 = sqlx::query_scalar(r#"SELECT id FROM acquisition_queue WHERE "ref" = 'ep2'"#)
        .fetch_one(&h.st.db)
        .await
        .unwrap();
    offer(&h, A, json!([])).await;
    h.set(&format!("plugin.{A}.searched"), "").await;
    let remove = async || {
        let uri = format!("/api/acquisition/queue/{row}?blocklist=true&search=true");
        h.call("DELETE", &uri, Some(&h.admin), None).await.0
    };

    // A removal its provider fails leaves no search behind.
    h.set(&format!("plugin.{A}.qfail"), "1").await;
    assert_eq!(remove().await, 502);
    h.set(&format!("plugin.{A}.qfail"), "").await;
    assert!(h.st.plugins.searching.media_ids().is_empty());
    tokio::time::sleep(Duration::from_millis(300)).await;

    let mut rx = h.st.hub.subscribe();
    let claim = h.st.plugins.sweeps.claims.lock(3).await;
    assert_eq!(remove().await, 204);
    queue_set(&h, A, 3, &[]).await;
    drop(claim);
    until("the search's end", Duration::from_secs(15), async || {
        h.st.plugins.searching.media_ids().is_empty() && !searched(&h, A).await.is_empty()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut told = vec![];
    while let Ok(bus) = rx.try_recv() {
        if let Bus::Sse(SseEvent::DownloadProgress { downloads, .. }) = &*bus {
            told.push(downloads.clone());
        }
    }
    let ours = |d: &fliks_server::events::event::Download| {
        d.state == DownloadState::Searching
            && d.queue_id == Some(row.into())
            && (d.season_number, d.episode_number) == (Some(1), Some(2))
    };
    assert!(told[0].len() == 2 && told[0].iter().any(ours), "{told:?}");
    let end = told.iter().position(|d| !d.iter().any(ours)).unwrap();
    assert!(
        told[end..]
            .iter()
            .flatten()
            .all(|d| d.episode_number != Some(2)),
        "{told:?}"
    );
    let asked = searched(&h, A).await;
    assert_eq!(
        asked.matches(&format!("{};", items[1])).count(),
        1,
        "{asked}"
    );
    h.finish().await;
    s.finish().await;
}

/// The search for another release does not wait for its row to close, then the rest of the media is asked for;
/// a plain blocklisted removal searches nothing its user gave up on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_search_ignores_the_row_it_stands_in_for() {
    let Some((h, s, items)) = series("sweep_leaving", |_| {}).await else {
        return;
    };
    queue_set(&h, A, 3, &["ep2"]).await;
    sqlx::raw_sql("UPDATE acquisition_queue SET season = 1, episode = 2")
        .execute(&h.st.db)
        .await
        .unwrap();
    let row: i32 = sqlx::query_scalar(r#"SELECT id FROM acquisition_queue WHERE "ref" = 'ep2'"#)
        .fetch_one(&h.st.db)
        .await
        .unwrap();
    offer(&h, A, json!([])).await;
    let remove = async |query: &str| {
        h.set(&format!("plugin.{A}.searched"), "").await;
        let uri = format!("/api/acquisition/queue/{row}?blocklist=true{query}");
        assert_eq!(h.call("DELETE", &uri, Some(&h.admin), None).await.0, 204);
    };
    let asked = async |n: usize| searched(&h, A).await.contains(&format!("{};", items[n]));

    remove("&search=true").await;
    until(
        "every episode's search",
        Duration::from_secs(15),
        async || asked(0).await && asked(1).await && asked(2).await,
    )
    .await;

    sqlx::query("UPDATE items SET monitored = false WHERE id = $1")
        .bind(items[1])
        .execute(&h.st.db)
        .await
        .unwrap();
    remove("").await;
    until("the sweep", Duration::from_secs(15), async || {
        asked(0).await && asked(2).await
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!asked(1).await, "an unmonitored episode is left alone");
    h.finish().await;
    s.finish().await;
}

/// A book with an ebook and an audiobook want, and an album of three wanted tracks and one unwanted, behind
/// one provider of both kinds that removes queue rows.
async fn book_and_album(tag: &str) -> Option<(H, Scratch)> {
    let (mut m, w) = fixture()?;
    let s = Scratch::create(tag).await?;
    let h = harness(&s, tag, |_| {}).await;
    hold_scheduled_sweep(&h).await;
    allow_unsigned(&h).await;
    m["routes"].as_array_mut().unwrap().extend([
        json!({"method": "GET", "path": "/search/:id", "policy": "read:Settings"}),
        json!({"method": "POST", "path": "/grab/:id", "policy": "read:Settings"}),
        json!({"method": "GET", "path": "/search/:id/items/:itemId", "policy": "read:Settings"}),
        json!({"method": "POST", "path": "/grab/:id/items/:itemId", "policy": "read:Settings"}),
        json!({"method": "POST", "path": "/qaction/remove", "policy": "read:Settings"}),
    ]);
    let work = json!({"search": "/search/:id", "grab": "/grab/:id"});
    let item = json!({"search": "/search/:id/items/:itemId", "grab": "/grab/:id/items/:itemId"});
    m["ui"]["releasePicker"] = json!({"book": {"work": work}, "album": {"item": item}});
    m["acquisition"]["queueActions"] = json!({"remove": "/qaction/remove"});
    let r = h.install(&pack(&m, "0.1.0", &w, None)).await;
    assert_eq!(r["status"], "active", "{r}");
    call(&h, A, "sources", &[("ids", "s"), ("kinds", "book,album")]).await;
    sqlx::raw_sql(
        r#"INSERT INTO libraries (id, name, "mediaTypes") VALUES (1, 'Books', '["book"]'), (2, 'Music', '["album"]');
           INSERT INTO library_folders ("libraryId", path) VALUES (1, '/nonexistent/b'), (2, '/nonexistent/a');
           INSERT INTO media (id, title, type, "libraryId", "folderName", year, monitored, status)
             VALUES (5, 'Some Book', 'book', 1, 'book', 2008, true, 'released'),
                    (6, 'Some Album', 'album', 2, 'album', 2009, true, 'released');
           INSERT INTO wants ("mediaId", family) VALUES (5, 'text'), (5, 'audio'), (6, 'audio');
           INSERT INTO editions (id, "mediaId", family) VALUES (60, 6, 'audio');
           INSERT INTO items (id, "mediaId", "editionId", title, monitored)
             VALUES (61, 6, 60, 'One', true), (62, 6, 60, 'Two', true), (63, 6, 60, 'Three', true),
                    (64, 6, 60, 'Four', false);
           INSERT INTO track_details ("itemId", "mediaId", "discNumber", position, "trackNumber")
             SELECT id, 6, 1, id - 60, id - 60 FROM items WHERE "mediaId" = 6;"#,
    )
    .execute(&s.pool)
    .await
    .unwrap();
    offer(&h, A, json!([release("a", 3)])).await;
    h.set(&format!("plugin.{A}.ref"), "new").await;
    Some((h, s))
}

async fn row_id(h: &H, r#ref: &str) -> i32 {
    sqlx::query_scalar(r#"SELECT id FROM acquisition_queue WHERE "ref" = $1"#)
        .bind(r#ref)
        .fetch_one(&h.st.db)
        .await
        .unwrap()
}

/// A replace acts for the want of its row only (`plugins.md` rule 68): a book's other want grabs as a plain one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_replace_acts_for_the_want_of_its_row_only() {
    let Some((h, s)) = book_and_album("sweep_replace_want").await else {
        return;
    };
    let sql = async |q: &'static str| {
        sqlx::raw_sql(q).execute(&h.st.db).await.unwrap();
    };
    queue_set(&h, A, 5, &["ebook", "audiobook"]).await;
    sql(r#"UPDATE acquisition_queue SET language = '', family = CASE "ref" WHEN 'ebook' THEN 'text' ELSE 'audio' END"#).await;
    let want = async |f| {
        acquisition::context(&h.st, 5, Some(f), None, None, None)
            .await
            .unwrap()
            .unwrap()
    };
    use fliks_domain::media::family::Family as F;
    let (text, audio) = (want(F::Text).await, want(F::Audio).await);
    let ask = Ask {
        manual: true,
        replace: Some(row_id(&h, "ebook").await),
        pick: None,
        ..Default::default()
    };

    // The audiobook grab replaces nothing: the transfers in flight hold it off, the ebook row stays.
    assert_eq!(
        h.st.plugins.acquire_with(&audio, &ask).await,
        Outcome::Skipped("in flight")
    );
    assert!(grabbed(&h, A, 5).await.is_none());
    assert!(setting(&h, "qaction.remove").await.is_none());
    // The ebook's own grab replaces its row.
    assert_eq!(
        h.st.plugins.acquire_with(&text, &ask).await,
        Outcome::Grabbed(A.into())
    );
    assert_eq!(grabbed(&h, A, 5).await.unwrap()["family"], "text");
    assert_eq!(
        setting(&h, "qaction.remove").await,
        Some(json!({"ref": "ebook"}))
    );

    // A row that names no want stands for every target of the call.
    queue_set(&h, A, 5, &["ebook", "audiobook"]).await;
    sql(r#"UPDATE acquisition_queue SET family = NULL, language = NULL WHERE "ref" = 'ebook'"#)
        .await;
    forget(&h).await;
    sql("DELETE FROM app_settings WHERE key LIKE 'plugin.%.qaction.remove'").await;
    assert_eq!(
        h.st.plugins.acquire_with(&audio, &ask).await,
        Outcome::Grabbed(A.into())
    );
    assert_eq!(grabbed(&h, A, 5).await.unwrap()["family"], "audio");
    assert_eq!(
        setting(&h, "qaction.remove").await,
        Some(json!({"ref": "ebook"}))
    );
    h.finish().await;
    s.finish().await;
}

/// A replace over every track of an album acts for its row's track only: the others grab as plain ones.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_replace_over_an_album_acts_for_the_track_of_its_row() {
    let Some((h, s)) = book_and_album("sweep_replace_album").await else {
        return;
    };
    queue_set(&h, A, 6, &["one", "two"]).await;
    sqlx::raw_sql(r#"UPDATE acquisition_queue SET "itemIds" = ARRAY[CASE "ref" WHEN 'one' THEN 61 ELSE 62 END]"#)
        .execute(&h.st.db)
        .await
        .unwrap();
    let two = row_id(&h, "two").await;
    let mut rx = h.st.hub.subscribe();
    let body = json!({"family": "audio", "replaceQueueId": two});
    let r = h
        .call("POST", "/api/media/6/grab-best", Some(&h.admin), Some(body))
        .await;
    assert_eq!(r.0, 202, "{:?}", r.1);
    let outcome = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Bus::Sse(SseEvent::AcquisitionGrabBest { payload }) = &*rx.recv().await.unwrap()
            {
                break payload.outcome.clone();
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(outcome, "grabbed");
    // Only the named row's track is grabbed, and only that row is removed, once.
    let tracks = [
        setting(&h, "grabbed.6.61").await.is_some(),
        setting(&h, "grabbed.6.62").await.is_some(),
        setting(&h, "grabbed.6.63").await.is_some(),
    ];
    assert_eq!(tracks, [false, true, false]);
    assert_eq!(
        setting(&h, "qaction.remove").await,
        Some(json!({"ref": "two"}))
    );
    let replaced = h.st.plugins.sweeps.replaced().clone();
    assert_eq!(
        replaced,
        std::collections::HashSet::from([(A.to_owned(), two)])
    );
    h.finish().await;
    s.finish().await;
}

/// A provider cooling answers 503: the target is asked again at the instant, and only that target.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cooling_unit_ask_is_asked_again_for_its_own_target() {
    let Some((h, s, items)) = series("sweep_cooling", |_| {}).await else {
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
    let Some((h, s, items)) = series("sweep_busy", |c| {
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
    let Some((h, s, _)) = series("sweep_searching", |_| {}).await else {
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
