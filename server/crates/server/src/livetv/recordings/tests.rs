//! Recordings against a real database and a fake engine: the drive, the guide, the rules and the routes.
use super::{Recording, drive, find, schedule};

mod import;
use crate::engine::testkit::{ok, status};
use crate::livetv::session::{self, Caps, Who};
use crate::livetv::tests::{Ctx, call, channel, ctx, source, stream, viewer};
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::path::PathBuf;

const LIST: &str = "/v1/live/recordings";
/// The engine echoes the request's token unless the open joined a running session.
const SELF: &str = "$capacityToken";

struct World {
    c: Ctx,
    uid: i32,
    token: String,
    a: i32,
    b: i32,
    src: i32,
    guide: i32,
    library: i32,
    dir: PathBuf,
    t0: DateTime<Utc>,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn set(pool: &PgPool, key: &str, value: &str) {
    sqlx::query(
        "INSERT INTO app_settings (key, value) VALUES ($1, $2) ON CONFLICT (key) DO UPDATE SET value = $2",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await
    .unwrap();
}

async fn library(pool: &PgPool, name: &str, kind: &str, folder: &str) -> i32 {
    let id: i32 = sqlx::query_scalar(
        r#"INSERT INTO libraries (name, "mediaTypes") VALUES ($1, jsonb_build_array($2)) RETURNING id"#,
    )
    .bind(name)
    .bind(kind)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO library_folders ("libraryId", path) VALUES ($1, $2)"#)
        .bind(id)
        .bind(folder)
        .execute(pool)
        .await
        .unwrap();
    id
}

async fn grant(pool: &PgPool, user: i32, library: i32) {
    sqlx::query(r#"INSERT INTO library_user_access ("userId", "libraryId") VALUES ($1, $2)"#)
        .bind(user)
        .bind(library)
        .execute(pool)
        .await
        .unwrap();
}

/// Channels A and B (guides `a`, `b`) on one source with one connection, and a series library.
async fn world(pool: PgPool) -> World {
    let c = ctx(pool).await;
    let (uid, token) = viewer(&c, "owner", false).await;
    let src = source(&c, "S1", "m3u", "http://h/x", 1).await;
    let a = channel(&c.pool, "A", "Live", true).await;
    let b = channel(&c.pool, "B", "Live", true).await;
    stream(&c.pool, a, src, "http://h/a.ts", 0).await;
    stream(&c.pool, b, src, "http://h/b.ts", 0).await;
    for (id, key) in [(a, "a"), (b, "b")] {
        sqlx::query(r#"UPDATE livetv_channels SET "guideChannelId" = $2 WHERE id = $1"#)
            .bind(id)
            .bind(key)
            .execute(&c.pool)
            .await
            .unwrap();
    }
    let guide =
        sqlx::query_scalar("INSERT INTO livetv_guide_sources (name) VALUES ('g') RETURNING id")
            .fetch_one(&c.pool)
            .await
            .unwrap();
    let dir = std::env::temp_dir().join(format!("fliks-rec-{}", crate::events::uuid_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let folder = dir.to_str().unwrap().to_owned();
    let lib = library(&c.pool, "Shows", "series", &folder).await;
    grant(&c.pool, uid, lib).await;
    set(&c.pool, "livetv_recording_series_library", &lib.to_string()).await;
    set(&c.pool, "livetv_slot_release_seconds", "0").await;
    let now = Utc::now();
    let t0 = now - Duration::nanoseconds(i64::from(now.timestamp_subsec_nanos()));
    c.fake.script("GET", LIST, vec![ok(json!([]))]);
    c.fake.script("POST", LIST, vec![status(200)]);
    drive::synced(&c.st);
    World {
        c,
        uid,
        token,
        a,
        b,
        src,
        guide,
        library: lib,
        dir,
        t0,
    }
}

impl World {
    /// A programme of `channel`'s guide, `from` minutes from now.
    async fn programme(&self, channel: &str, from: i64, len: i64, title: &str) -> DateTime<Utc> {
        let starts = self.t0 + Duration::minutes(from);
        sqlx::query(
            r#"INSERT INTO livetv_programs ("guideSourceId", "guideChannelId", "startsAt", "endsAt", title)
               VALUES ($1, $2, $3, $4, $5)"#,
        )
        .bind(self.guide)
        .bind(channel)
        .bind(starts)
        .bind(starts + Duration::minutes(len))
        .bind(title)
        .execute(&self.c.pool)
        .await
        .unwrap();
        starts
    }

    async fn clear_guide(&self) {
        sqlx::query("DELETE FROM livetv_programs")
            .execute(&self.c.pool)
            .await
            .unwrap();
    }

    async fn ask(&self, token: &str, channel: i32, starts: DateTime<Utc>) -> (u16, Value) {
        let body = json!({"channelId": channel, "startsAt": starts.to_rfc3339(), "mediaType": "series",
                          "padBefore": 0, "padAfter": 0});
        call(
            &self.c.app,
            "POST",
            "/api/livetv/recordings",
            token,
            Some(body),
        )
        .await
    }

    /// Schedules the programme of `channel` at `starts` for the owner and returns the row's id.
    async fn record(&self, channel: i32, starts: DateTime<Utc>) -> i32 {
        let (s, v) = self.ask(&self.token, channel, starts).await;
        assert_eq!(s, 201, "{v}");
        v["id"].as_i64().unwrap() as i32
    }

    async fn rule(&self, channel: i32, starts: DateTime<Utc>) -> (u16, Value) {
        let body = json!({"channelId": channel, "startsAt": starts.to_rfc3339(), "mediaType": "series",
                          "padBefore": 0, "padAfter": 0});
        call(
            &self.c.app,
            "POST",
            "/api/livetv/recording-rules",
            &self.token,
            Some(body),
        )
        .await
    }

    async fn row(&self, id: i32) -> Recording {
        find(&self.c.pool, id).await.unwrap().expect("row")
    }

    async fn rows(&self) -> Vec<Recording> {
        sqlx::query_as(r#"SELECT * FROM livetv_recordings ORDER BY "startsAt", id"#)
            .fetch_all(&self.c.pool)
            .await
            .unwrap()
    }

    async fn pass(&self) {
        drive::pass(&self.c.st).await;
    }

    fn posted(&self) -> Vec<Value> {
        let seen = self.c.fake.seen("POST", LIST);
        seen.into_iter().map(|s| s.body).collect()
    }

    /// The engine lists `recording` in `state` on the token the host opened it with.
    fn lists(&self, id: i32, state: &str, reason: Option<&str>) {
        let token = self.posted()[0]["capacityToken"].clone();
        let snap = json!({"recordingId": id.to_string(), "channelId": self.a.to_string(), "capacityToken": token,
            "connection": "c1", "upstream": 0, "upstreamUrl": "http://h/a.ts", "upstreamPriority": 0, "tags": {},
            "state": state, "reason": reason, "parts": 1, "bytes": 10.0});
        self.c.fake.script("GET", LIST, vec![ok(json!([snap]))]);
        for method in ["PATCH", "DELETE"] {
            self.c
                .fake
                .script(method, &format!("{LIST}/{id}"), vec![status(200)]);
        }
    }

    /// A recording of channel A running now.
    async fn running(&self) -> i32 {
        let starts = self.programme("a", -1, 30, "Show").await;
        let id = self.record(self.a, starts).await;
        self.pass().await;
        assert_eq!(self.row(id).await.state, "recording");
        self.lists(id, "recording", None);
        id
    }

    /// One part with data in the row's directory.
    async fn part(&self, id: i32) {
        let dir = self.row(id).await.staging_dir.expect("directory");
        std::fs::write(format!("{dir}/part-000.ts"), b"x").unwrap();
    }

    /// Opens a viewer; `token` is the engine's answer, another hold's when the open joins it.
    /// Opens a viewer; `token` is the engine's answer, another hold's when the open joins it.
    async fn open(
        &self,
        channel: i32,
        sid: &str,
        token: &str,
    ) -> Result<session::Opened, session::PlayError> {
        let answer = json!({"sessionId": sid, "playPath": "/p", "mode": "remux", "upstream": 0,
            "capacityToken": token, "dvrWindowSeconds": 900.0, "segmentSeconds": 2.0, "qoePipeline": {}});
        self.c.fake.script("POST", "/v1/live", vec![ok(answer)]);
        let streams = session::load_streams(&self.c.pool, channel, true)
            .await
            .unwrap();
        let who = Who {
            id: self.uid,
            username: "owner".into(),
            remote: false,
        };
        session::open(
            &self.c.st,
            channel,
            "x",
            streams,
            &who,
            Caps::default(),
            None,
        )
        .await
    }

    /// The engine reports the feed of the viewer's hold.
    async fn feeds(&self, url: &str) -> String {
        let token = session::peek(&self.c.st).1[0].0.clone();
        let ev = serde_json::from_value(
            json!({"type": "LiveAttempt", "capacityToken": token, "upstream": 0,
            "upstreamUrl": url, "upstreamPriority": 0, "connection": "c0"}),
        )
        .unwrap();
        session::events::on_event(&self.c.st, &ev).await;
        token
    }

    async fn end_at(&self, id: i32, from: i64) {
        sqlx::query(r#"UPDATE livetv_recordings SET "startsAt" = $2, "endsAt" = $3 WHERE id = $1"#)
            .bind(id)
            .bind(self.t0 + Duration::minutes(from - 30))
            .bind(self.t0 + Duration::minutes(from))
            .execute(&self.c.pool)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrations = false)]
async fn a_recording_and_a_viewer_share_one_tuner(pool: PgPool) {
    let w = world(pool).await;
    assert!(w.open(w.a, "s1", SELF).await.is_ok());
    w.feeds("http://h/a.ts").await;
    let id = {
        let starts = w.programme("a", -1, 30, "Show").await;
        w.record(w.a, starts).await
    };
    w.pass().await;
    assert_eq!(w.row(id).await.state, "recording");
    assert!(
        w.c.fake.order().iter().all(|r| !r.contains("/pipes/")),
        "no viewer is ended for a channel it already reads"
    );
    assert_eq!(session::peek(&w.c.st).0, ["s1"]);
    assert_eq!(
        w.posted()[0]["upstreams"][0]["atCapacity"],
        true,
        "the engine hears that the source is full, and joins the running feed"
    );
}

#[sqlx::test(migrations = false)]
async fn the_connection_taken_ends_every_viewer_on_it(pool: PgPool) {
    let w = world(pool).await;
    assert!(w.open(w.b, "s1", SELF).await.is_ok());
    let held = w.feeds("http://h/b.ts").await;
    assert!(
        w.open(w.b, "s2", &held).await.is_ok(),
        "a second viewer joins"
    );
    w.c.fake.script(
        "DELETE",
        &format!("/v1/live/pipes/{held}"),
        vec![status(200)],
    );
    let starts = w.programme("a", -1, 30, "Show").await;
    let id = w.record(w.a, starts).await;
    w.pass().await;
    for _ in 0..100 {
        if w.row(id).await.state == "recording" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(w.row(id).await.state, "recording");
    let gone = w.c.fake.seen("DELETE", &format!("/v1/live/pipes/{held}"));
    assert_eq!(gone.len(), 1, "one pipe holds both viewers");
    assert_eq!(gone[0].query, "reason=recording");
    let (_, holds) = session::peek(&w.c.st);
    assert_eq!(holds.len(), 1);
    assert_ne!(holds[0].0, held, "the recording's hold is what is left");
}

#[sqlx::test(migrations = false)]
async fn a_recording_the_engine_leaves_without_a_connection_takes_one(pool: PgPool) {
    let w = world(pool).await;
    let id = w.running().await;
    assert!(w.open(w.b, "s1", SELF).await.is_ok());
    let recording = w.posted()[0]["capacityToken"].clone();
    let viewer = session::peek(&w.c.st)
        .1
        .into_iter()
        .find(|h| recording != h.0.as_str())
        .expect("the viewer's hold")
        .0;
    w.c.fake.script(
        "DELETE",
        &format!("/v1/live/pipes/{viewer}"),
        vec![status(200)],
    );
    let snap = json!({"recordingId": id.to_string(), "channelId": w.a.to_string(),
        "capacityToken": recording, "connection": null, "upstream": 0, "upstreamUrl": "http://h/a.ts",
        "upstreamPriority": 0, "tags": {}, "state": "retrying", "reason": null, "parts": 1, "bytes": 0.0});
    w.c.fake.script("GET", LIST, vec![ok(json!([snap]))]);
    w.pass().await;
    for _ in 0..100 {
        if w.posted().len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(w.c.fake.seen("DELETE", &format!("{LIST}/{id}")).len(), 1);
    let pipe = w.c.fake.seen("DELETE", &format!("/v1/live/pipes/{viewer}"));
    assert_eq!(pipe.len(), 1);
    assert_eq!(w.posted().len(), 2);
}

#[sqlx::test(migrations = false)]
async fn a_viewer_on_the_recorded_channel_gives_way_on_the_second_pass(pool: PgPool) {
    let w = world(pool).await;
    let id = w.running().await;
    assert!(w.open(w.a, "s1", SELF).await.is_ok());
    let recording = w.posted()[0]["capacityToken"].clone();
    let viewer = session::peek(&w.c.st)
        .1
        .into_iter()
        .find(|h| recording != h.0.as_str())
        .expect("the viewer's hold")
        .0;
    let fed = serde_json::from_value(
        json!({"type": "LiveAttempt", "capacityToken": viewer, "upstream": 0,
        "upstreamUrl": "http://h/a.ts", "upstreamPriority": 0, "connection": "c0"}),
    )
    .unwrap();
    session::events::on_event(&w.c.st, &fed).await;
    let pipe = format!("/v1/live/pipes/{viewer}");
    w.c.fake.script("DELETE", &pipe, vec![status(200)]);
    let snap = json!({"recordingId": id.to_string(), "channelId": w.a.to_string(),
        "capacityToken": recording, "connection": null, "upstream": 0, "upstreamUrl": "http://h/a.ts",
        "upstreamPriority": 0, "tags": {}, "state": "retrying", "reason": null, "parts": 1, "bytes": 0.0});
    w.c.fake.script("GET", LIST, vec![ok(json!([snap]))]);
    w.pass().await;
    assert!(w.c.fake.seen("DELETE", &pipe).is_empty(), "one hiccup");
    w.pass().await;
    for _ in 0..100 {
        if w.posted().len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(w.c.fake.seen("DELETE", &pipe).len(), 1);
    assert_eq!(w.posted().len(), 2);
}

#[sqlx::test(migrations = false)]
async fn a_user_with_cancelled_requests_of_both_kinds_can_be_deleted(pool: PgPool) {
    let w = world(pool).await;
    let (_, admin) = viewer(&w.c, "admin", true).await;
    let starts = w.programme("a", 60, 30, "Show").await;
    let id = w.record(w.a, starts).await;
    let (s, v) = w.rule(w.a, starts).await;
    assert_eq!(s, 201, "{v}");
    let url = format!("/api/livetv/recordings/{id}");
    let (s, v) = call(&w.c.app, "DELETE", &url, &w.token, None).await;
    assert_eq!(s, 200, "{v}");
    let url = format!("/api/users/{}", w.uid);
    let (s, v) = call(&w.c.app, "DELETE", &url, &admin, None).await;
    assert_eq!(s, 200, "{v}");
}

#[sqlx::test(migrations = false)]
async fn two_recordings_starting_together_take_two_viewers(pool: PgPool) {
    let w = world(pool).await;
    sqlx::query(r#"UPDATE livetv_sources SET "maxStreams" = 2 WHERE id = $1"#)
        .bind(w.src)
        .execute(&w.c.pool)
        .await
        .unwrap();
    assert!(w.open(w.b, "s1", SELF).await.is_ok());
    assert!(w.open(w.b, "s2", SELF).await.is_ok());
    let viewers: Vec<String> = session::peek(&w.c.st).1.into_iter().map(|h| h.0).collect();
    // Held, so neither take ends during the pass: one that does defers the other to the next pass.
    let takes: Vec<_> = viewers
        .iter()
        .map(|token| {
            let pipe = format!("/v1/live/pipes/{token}");
            w.c.fake.script("DELETE", &pipe, vec![status(200)]);
            w.c.fake.pause("DELETE", &pipe)
        })
        .collect();
    for (channel, key) in [(w.a, "a"), (w.b, "b")] {
        let starts = w.programme(key, -1, 30, "Show").await;
        w.record(channel, starts).await;
    }
    w.pass().await;
    for take in takes {
        take.reached().await;
        take.release();
    }
    for _ in 0..100 {
        if w.posted().len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    for token in &viewers {
        let ended = w.c.fake.seen("DELETE", &format!("/v1/live/pipes/{token}"));
        assert_eq!(ended.len(), 1);
    }
}

#[sqlx::test(migrations = false)]
async fn a_running_recording_takes_the_corrected_start(pool: PgPool) {
    let w = world(pool).await;
    let id = w.running().await;
    w.clear_guide().await;
    let earlier = w.programme("a", -3, 30, "Show").await;
    schedule::guide_changed(&w.c.st).await;
    let row = w.row(id).await;
    assert_eq!((row.starts_at, row.state.as_str()), (earlier, "recording"));
}

#[sqlx::test(migrations = false)]
async fn two_passes_at_once_open_once(pool: PgPool) {
    let w = world(pool).await;
    let starts = w.programme("a", -1, 30, "Show").await;
    let id = w.record(w.a, starts).await;
    let held = w.c.fake.pause("POST", LIST);
    tokio::join!(w.pass(), w.pass(), async {
        held.reached().await;
        w.lists(id, "recording", None);
        held.release();
    });
    assert_eq!(w.posted().len(), 1);
}

#[sqlx::test(migrations = false)]
async fn a_start_whose_answer_was_lost_gets_its_hold_back(pool: PgPool) {
    let w = world(pool).await;
    let starts = w.programme("a", -1, 30, "Show").await;
    let id = w.record(w.a, starts).await;
    w.c.fake.script("POST", LIST, vec![status(500)]);
    w.pass().await;
    assert!(session::peek(&w.c.st).1.is_empty());
    w.lists(id, "recording", None);
    w.pass().await;
    let holds = session::peek(&w.c.st).1;
    assert_eq!(holds.len(), 1);
    assert_eq!(w.posted()[0]["capacityToken"], holds[0].0.as_str());
    assert_eq!(w.row(id).await.state, "recording");
}

#[sqlx::test(migrations = false)]
async fn a_rule_never_joins_a_row_its_owner_may_not_see(pool: PgPool) {
    let w = world(pool).await;
    let (other, other_token) = viewer(&w.c, "other", false).await;
    grant(&w.c.pool, other, w.library).await;
    sqlx::query(r#"UPDATE livetv_channels SET "groupName" = 'Sports' WHERE id = $1"#)
        .bind(w.b)
        .execute(&w.c.pool)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO livetv_group_access ("userId", "groupName") VALUES ($1, 'Sports')"#)
        .bind(other)
        .execute(&w.c.pool)
        .await
        .unwrap();
    set(
        &w.c.pool,
        fliks_domain::livetv::access::RESTRICTED_KEY,
        r#"["Sports"]"#,
    )
    .await;
    let lib = w.library.to_string();
    set(&w.c.pool, "livetv_recording_restricted_library", &lib).await;
    let starts = w.programme("a", 60, 30, "Show").await;
    w.programme("b", 60, 30, "Show").await;
    let (s, v) = w.ask(&other_token, w.b, starts).await;
    assert_eq!(s, 201, "{v}");
    let body = json!({"channelId": w.a, "startsAt": starts.to_rfc3339(), "mediaType": "series",
                      "anyChannel": true});
    let (s, v) = call(
        &w.c.app,
        "POST",
        "/api/livetv/recording-rules",
        &w.token,
        Some(body),
    )
    .await;
    assert_eq!(s, 201, "{v}");
    let mut channels: Vec<_> = w.rows().await.into_iter().map(|r| r.channel_id).collect();
    channels.sort();
    assert_eq!(channels, [Some(w.a), Some(w.b)]);
}

#[sqlx::test(migrations = false)]
async fn a_rule_on_a_numbered_guide_skips_what_is_already_on_disk(pool: PgPool) {
    let w = world(pool).await;
    let lib = w.library;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO media (id, title, type, "libraryId", "folderName") VALUES (900, 'Show', 'series', {lib}, 'Show');
           INSERT INTO editions (id, "mediaId", family) VALUES (900, 900, 'video');
           INSERT INTO item_groups (id, "mediaId", number) VALUES (900, 900, 1);
           INSERT INTO items (id, "mediaId", "editionId", "groupId", number) VALUES (900, 900, 900, 900, 2);
           INSERT INTO media_files (id, "mediaId", "relativePath", size, quality, "folderId")
             VALUES (900, 900, 'e.mkv', 1, 'x', (SELECT id FROM library_folders WHERE "libraryId" = {lib}));
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version) VALUES (900, 900, 900, 0);"#
    )))
    .execute(&w.c.pool)
    .await
    .unwrap();
    let held = w.programme("a", 60, 30, "Show").await;
    let missing = w.programme("a", 120, 30, "Show").await;
    sqlx::query(
        r#"UPDATE livetv_programs SET "seasonNumber" = 1,
           "episodeNumber" = CASE WHEN "startsAt" = $1 THEN 2 ELSE 3 END"#,
    )
    .bind(held)
    .execute(&w.c.pool)
    .await
    .unwrap();
    let (s, v) = w.rule(w.a, held).await;
    assert_eq!(s, 201, "{v}");
    let starts: Vec<_> = w.rows().await.iter().map(|r| r.starts_at).collect();
    assert_eq!(starts, [missing]);
}

#[sqlx::test(migrations = false)]
async fn two_episodes_that_slip_together_both_move(pool: PgPool) {
    let w = world(pool).await;
    let episode = async |from: i64, number: i32| {
        let starts = w.programme("a", from, 60, "Show").await;
        sqlx::query(
            r#"UPDATE livetv_programs SET "seasonNumber" = 1, "episodeNumber" = $2 WHERE "startsAt" = $1"#,
        )
        .bind(starts)
        .bind(number)
        .execute(&w.c.pool)
        .await
        .unwrap();
        starts
    };
    let first = episode(60, 1).await;
    let second = episode(120, 2).await;
    let ids = [w.record(w.a, first).await, w.record(w.a, second).await];
    w.clear_guide().await;
    episode(60, 0).await;
    episode(120, 1).await;
    let third = episode(180, 2).await;
    schedule::guide_changed(&w.c.st).await;
    assert_eq!(w.row(ids[0]).await.starts_at, second);
    assert_eq!(w.row(ids[1]).await.starts_at, third);
}

#[sqlx::test(migrations = false)]
async fn a_restriction_marks_a_group_sql_would_fold_differently(pool: PgPool) {
    let w = world(pool).await;
    // SQL's btrim keeps the no-break space the restriction key trims.
    sqlx::query(r#"UPDATE livetv_channels SET "groupName" = $1 WHERE id = $2"#)
        .bind("Érotique\u{a0}")
        .bind(w.a)
        .execute(&w.c.pool)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO livetv_group_access ("userId", "groupName") VALUES ($1, 'Érotique')"#,
    )
    .bind(w.uid)
    .execute(&w.c.pool)
    .await
    .unwrap();
    let starts = w.programme("a", 60, 30, "Show").await;
    let id = w.record(w.a, starts).await;
    set(&w.c.pool, "livetv_restricted_groups", r#"["ÉROTIQUE"]"#).await;
    let lib = w.library.to_string();
    set(&w.c.pool, "livetv_recording_restricted_library", &lib).await;
    schedule::sweep(&w.c.st).await;
    assert!(w.row(id).await.restricted);
}

#[sqlx::test(migrations = false)]
async fn a_restriction_marks_a_group_the_database_lower_cases_to_it(pool: PgPool) {
    let w = world(pool).await;
    sqlx::query(r#"UPDATE livetv_channels SET "groupName" = $1 WHERE id = $2"#)
        .bind("D\u{130}Z\u{130}")
        .bind(w.a)
        .execute(&w.c.pool)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO livetv_group_access ("userId", "groupName") VALUES ($1, 'dizi')"#)
        .bind(w.uid)
        .execute(&w.c.pool)
        .await
        .unwrap();
    let starts = w.programme("a", 60, 30, "Show").await;
    let id = w.record(w.a, starts).await;
    set(&w.c.pool, "livetv_restricted_groups", r#"["dizi"]"#).await;
    let lib = w.library.to_string();
    set(&w.c.pool, "livetv_recording_restricted_library", &lib).await;
    schedule::sweep(&w.c.st).await;
    assert!(w.row(id).await.restricted);
}

#[sqlx::test(migrations = false)]
async fn a_cut_connection_is_resumed_with_fresh_upstreams(pool: PgPool) {
    let w = world(pool).await;
    let id = w.running().await;
    w.lists(id, "retrying", None);
    w.pass().await;
    let patch = format!("{LIST}/{id}");
    let sent = w.c.fake.seen("PATCH", &patch);
    assert_eq!(
        sent.last().unwrap().body["upstreams"][0]["url"],
        "http://h/a.ts"
    );
    assert_eq!(w.row(id).await.state, "recording");
    w.lists(id, "recording", None);
    w.pass().await;
    assert_eq!(w.c.fake.seen("PATCH", &patch).len(), sent.len());
}

#[sqlx::test(migrations = false)]
async fn a_restarted_server_keeps_the_recording_and_its_hold(pool: PgPool) {
    let w = world(pool).await;
    let id = w.running().await;
    let restarted = crate::state::AppState::new(
        w.c.pool.clone(),
        (*w.c.st.cfg).clone(),
        "0123456789abcdef0123456789abcdef",
    );
    restarted.engine.start(w.c.pool.clone(), 4849).await;
    w.c.fake.script("GET", "/v1/live", vec![ok(json!([]))]);
    w.c.fake
        .script("GET", "/v1/live/pipes", vec![ok(json!([]))]);
    session::events::resync(&restarted).await.unwrap();
    assert_eq!(session::peek(&restarted).1.len(), 1);
    session::events::resync(&restarted).await.unwrap();
    assert_eq!(
        session::peek(&restarted).1.len(),
        1,
        "kept through a resync"
    );
    drive::pass(&restarted).await;
    assert_eq!(w.posted().len(), 1);
    assert_eq!(w.row(id).await.state, "recording");
}

#[sqlx::test(migrations = false)]
async fn a_container_back_after_the_end_hands_the_parts_to_the_import(pool: PgPool) {
    let w = world(pool).await;
    let id = w.running().await;
    w.part(id).await;
    w.end_at(id, -10).await;
    w.c.fake.script("GET", LIST, vec![ok(json!([]))]);
    w.pass().await;
    assert_eq!(w.row(id).await.state, "importing");
}

#[sqlx::test(migrations = false)]
async fn an_end_the_event_stream_missed_is_read_from_the_list(pool: PgPool) {
    let w = world(pool).await;
    let id = w.running().await;
    w.part(id).await;
    sqlx::query(r#"UPDATE livetv_recordings SET "startsAt" = now() - interval '1 hour', "endsAt" = now() - interval '30 minutes' WHERE id = $1"#)
        .bind(id)
        .execute(&w.c.pool)
        .await
        .unwrap();
    w.lists(id, "ended", Some("completed"));
    w.pass().await;
    assert_eq!(w.row(id).await.state, "importing");
}

#[sqlx::test(migrations = false)]
async fn a_start_that_was_missed_fails(pool: PgPool) {
    let w = world(pool).await;
    let starts = w.programme("a", 60, 30, "Show").await;
    let id = w.record(w.a, starts).await;
    w.end_at(id, -10).await;
    w.pass().await;
    let row = w.row(id).await;
    assert_eq!(
        (row.state.as_str(), row.reason.as_deref()),
        ("failed", Some("missed"))
    );
    assert!(w.posted().is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_moved_extended_or_removed_programme_is_followed(pool: PgPool) {
    let w = world(pool).await;
    let starts = w.programme("a", 60, 30, "Show").await;
    let id = w.record(w.a, starts).await;

    w.clear_guide().await;
    schedule::guide_changed(&w.c.st).await;
    assert_eq!(
        w.row(id).await.starts_at,
        starts,
        "an empty guide changes nothing"
    );

    let later = w.programme("a", 90, 45, "Show").await;
    schedule::guide_changed(&w.c.st).await;
    let row = w.row(id).await;
    assert_eq!(
        (row.starts_at, row.ends_at),
        (later, later + Duration::minutes(45))
    );

    sqlx::query(r#"UPDATE livetv_channels SET "guideShiftMinutes" = 60 WHERE id = $1"#)
        .bind(w.a)
        .execute(&w.c.pool)
        .await
        .unwrap();
    schedule::guide_changed(&w.c.st).await;
    assert_eq!(
        w.row(id).await.starts_at,
        later + Duration::minutes(60),
        "a shift change"
    );

    w.clear_guide().await;
    w.programme("a", 90, 45, "Other").await;
    schedule::guide_changed(&w.c.st).await;
    assert_eq!(w.row(id).await.state, "scheduled", "asked by hand: kept");
}

#[sqlx::test(migrations = false)]
async fn a_rule_row_goes_with_its_programme_and_a_cancelled_episode_stays_cancelled(pool: PgPool) {
    let w = world(pool).await;
    // Either side of a clock change the daily airing is an hour apart in UTC.
    let first = w.programme("a", 24 * 60, 30, "Daily").await;
    w.programme("a", 48 * 60 - 60, 30, "Daily").await;
    let (s, v) = w.rule(w.a, first).await;
    assert_eq!((s, w.rows().await.len()), (201, 2), "{v}");

    let id = w.rows().await[0].id;
    let (s, _) = call(
        &w.c.app,
        "DELETE",
        &format!("/api/livetv/recordings/{id}"),
        &w.token,
        None,
    )
    .await;
    assert_eq!(s, 200);
    schedule::guide_changed(&w.c.st).await;
    let states: Vec<String> = w.rows().await.into_iter().map(|r| r.state).collect();
    assert_eq!(states, ["cancelled", "scheduled"]);

    w.clear_guide().await;
    w.programme("a", 48 * 60 - 60, 30, "Film").await;
    schedule::guide_changed(&w.c.st).await;
    assert_eq!(w.rows().await.len(), 1, "only a rule wanted the other one");
}

#[sqlx::test(migrations = false)]
async fn one_of_two_people_leaves_and_is_not_added_back(pool: PgPool) {
    let w = world(pool).await;
    let (other, other_token) = viewer(&w.c, "other", false).await;
    grant(&w.c.pool, other, w.library).await;
    let starts = w.programme("a", 60, 30, "Show").await;
    let (s, v) = w.rule(w.a, starts).await;
    assert_eq!(s, 201, "{v}");
    let id = w.rows().await[0].id;
    let (s, v) = w.ask(&other_token, w.a, starts).await;
    assert_eq!((s, v["id"].as_i64()), (200, Some(i64::from(id))));

    let (s, _) = call(
        &w.c.app,
        "DELETE",
        &format!("/api/livetv/recordings/{id}"),
        &w.token,
        None,
    )
    .await;
    assert_eq!(s, 200);
    schedule::guide_changed(&w.c.st).await;
    assert_eq!(w.row(id).await.state, "scheduled");
    let asking: Vec<i32> = sqlx::query_scalar(
        r#"SELECT DISTINCT "userId" FROM livetv_recording_requests WHERE "recordingId" = $1 AND NOT "left""#,
    )
    .bind(id)
    .fetch_all(&w.c.pool)
    .await
    .unwrap();
    assert_eq!(asking, [other]);
}

#[sqlx::test(migrations = false)]
async fn a_source_switched_off_and_on_keeps_the_schedule(pool: PgPool) {
    let w = world(pool).await;
    let starts = w.programme("a", 60, 30, "Show").await;
    let id = w.record(w.a, starts).await;
    let status = async || {
        let row = w.row(id).await;
        drive::planned(&w.c.st, &[row]).await.unwrap()[&id].status
    };
    let switch = async |on: bool| {
        sqlx::query("UPDATE livetv_sources SET enabled = $2 WHERE id = $1")
            .bind(w.src)
            .bind(on)
            .execute(&w.c.pool)
            .await
            .unwrap();
        schedule::guide_changed(&w.c.st).await;
    };
    switch(false).await;
    assert_eq!(w.row(id).await.state, "scheduled");
    assert_eq!(
        status().await,
        fliks_domain::livetv::recording_plan::Status::Conflict
    );
    switch(true).await;
    assert_eq!(
        status().await,
        fliks_domain::livetv::recording_plan::Status::Ok
    );
}

#[sqlx::test(migrations = false)]
async fn access_lost_drops_the_scheduled_row_and_cancels_the_running_one(pool: PgPool) {
    let w = world(pool).await;
    let id = w.running().await;
    let starts = w.programme("b", 60, 30, "Later").await;
    let later = w.record(w.b, starts).await;

    let (s, _) = call(&w.c.app, "POST", "/api/auth/logout", &w.token, None).await;
    assert!(s < 300, "{s}");
    schedule::sweep(&w.c.st).await;
    assert_eq!(
        w.row(id).await.state,
        "recording",
        "logging out stops nothing"
    );

    sqlx::query("UPDATE users SET enabled = false WHERE id = $1")
        .bind(w.uid)
        .execute(&w.c.pool)
        .await
        .unwrap();
    schedule::sweep(&w.c.st).await;
    assert_eq!(w.row(id).await.state, "cancelled");
    assert!(find(&w.c.pool, later).await.unwrap().is_none());
    w.pass().await;
    assert_eq!(w.c.fake.seen("DELETE", &format!("{LIST}/{id}")).len(), 1);
}

#[sqlx::test(migrations = false)]
async fn a_target_unset_or_closed_refuses_recording_and_rule(pool: PgPool) {
    let w = world(pool).await;
    let starts = w.programme("a", 60, 30, "Show").await;
    let codes = async |token: &str| {
        let (s, v) = w.ask(token, w.a, starts).await;
        let body =
            json!({"channelId": w.a, "startsAt": starts.to_rfc3339(), "mediaType": "series"});
        let (s2, v2) = call(
            &w.c.app,
            "POST",
            "/api/livetv/recording-rules",
            token,
            Some(body),
        )
        .await;
        assert_eq!((s, &v["code"]), (s2, &v2["code"]));
        (s, v["code"].as_str().unwrap_or_default().to_owned())
    };
    let (_, stranger) = viewer(&w.c, "stranger", false).await;
    assert_eq!(
        codes(&stranger).await,
        (409, "livetv_recording_no_access".into())
    );
    sqlx::query("DELETE FROM app_settings WHERE key = 'livetv_recording_series_library'")
        .execute(&w.c.pool)
        .await
        .unwrap();
    assert_eq!(
        codes(&w.token).await,
        (409, "livetv_recording_no_library".into())
    );
    set(
        &w.c.pool,
        fliks_domain::livetv::access::RESTRICTED_KEY,
        r#"["Live"]"#,
    )
    .await;
    sqlx::query(r#"INSERT INTO livetv_group_access ("userId", "groupName") VALUES ($1, 'Live')"#)
        .bind(w.uid)
        .execute(&w.c.pool)
        .await
        .unwrap();
    assert_eq!(
        codes(&w.token).await,
        (409, "livetv_recording_restricted".into())
    );
    assert!(w.rows().await.is_empty());
}

#[sqlx::test(migrations = false)]
async fn merged_channels_keep_one_row_and_a_deleted_one_fails_it(pool: PgPool) {
    let w = world(pool).await;
    let starts = w.programme("a", 60, 30, "Show").await;
    w.programme("b", 60, 30, "Show").await;
    let kept = w.record(w.a, starts).await;
    let other = w.record(w.b, starts).await;
    let (_, admin) = viewer(&w.c, "admin", true).await;
    let (s, v) = call(
        &w.c.app,
        "POST",
        "/api/livetv/admin/channels/merge",
        &admin,
        Some(json!({"targetChannelId": w.a, "sourceChannelIds": [w.b]})),
    )
    .await;
    assert!(s < 300, "{s} {v}");
    assert_eq!(w.row(kept).await.channel_id, Some(w.a));
    assert_eq!(w.row(other).await.state, "cancelled");

    sqlx::query("DELETE FROM livetv_channels WHERE id = $1")
        .bind(w.a)
        .execute(&w.c.pool)
        .await
        .unwrap();
    schedule::guide_changed(&w.c.st).await;
    let row = w.row(kept).await;
    assert_eq!(
        (row.state.as_str(), row.reason.as_deref()),
        ("failed", Some("channel_gone"))
    );
}
