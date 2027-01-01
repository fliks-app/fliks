//! Playback of a share (`shares.md` rules 31-36) through the router and a fake engine.
use super::*;
use crate::{access::share, auth_token::ShareScope, shares::play::revoke_share};

const SIDS: [&str; 6] = ["s1", "s2", "s3", "s4", "s5", "s6"];

/// A stack whose engine numbers its sessions `s1`, `s2`, ... and a link share of the clip.
async fn shared(pool: PgPool, max_viewers: i32) -> (Ctx, i32) {
    let mut features = RUNTIME.to_vec();
    features.push("revoke");
    let c = ctx_with(pool, true, &features).await;
    let opens = SIDS
        .iter()
        .map(|sid| {
            let mut open = golden().0;
            open["sessionId"] = (*sid).into();
            ok(open)
        })
        .collect();
    c.fake.script("POST", "/v1/sessions", opens);
    for sid in SIDS {
        c.fake
            .script("DELETE", &format!("/v1/sessions/{sid}"), vec![status(204)]);
        c.fake.script(
            "POST",
            &format!("/v1/sessions/{sid}/heartbeat"),
            vec![ok(json!({"sessionLost": false}))],
        );
    }
    c.fake.script("POST", "/v1/revoke", vec![status(204)]);
    let id: i32 = sqlx::query_scalar(
        r#"INSERT INTO shares ("ownerId", name, token, stamp, "maxViewers")
           VALUES ($1, 'Night', 'l', 'st', $2) RETURNING id"#,
    )
    .bind(c.user)
    .bind(max_viewers)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO share_targets ("shareId", "mediaId") VALUES ($1, $2)"#)
        .bind(id)
        .bind(c.media)
        .execute(&c.pool)
        .await
        .unwrap();
    (c, id)
}

async fn token(c: &Ctx, id: i32, guest: &str, bound: Option<(i32, ShareScope)>) -> String {
    let s = share::load(&c.pool, id, "st", None).await.unwrap().unwrap();
    let bound = bound.map(|(f, scope)| (f as u32, scope));
    s.token(&c.st, guest, bound).unwrap().token
}

async fn open(c: &Ctx, token: &str, query: &str) -> (u16, Value) {
    let uri = format!("/api/stream/{}/playback-info{query}", c.file);
    call(c, "POST", &uri, token, Some(device())).await
}

fn owners(c: &Ctx) -> Vec<String> {
    c.st.presence
        .list()
        .into_iter()
        .map(|l| l.owner_key)
        .collect()
}

/// A second title in the same library, not shared.
async fn unshared(c: &Ctx) -> (i32, i32) {
    let media: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, "type", "libraryId")
           SELECT 'Other', 'movie', "libraryId" FROM media WHERE id = $1 RETURNING id"#,
    )
    .bind(c.media)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let file: i32 = sqlx::query_scalar(
        r#"INSERT INTO media_files ("relativePath", size, quality, "streamInfo", "mediaId", "folderId")
           SELECT 'other.mkv', 1, '720p', "streamInfo", $2, "folderId" FROM media_files WHERE id = $1
           RETURNING id"#,
    )
    .bind(c.file)
    .bind(media)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    fs::write(c.dir.join("other.mkv"), b"x").unwrap();
    (media, file)
}

#[sqlx::test(migrations = false)]
async fn a_share_plays_with_nothing_of_the_account(pool: PgPool) {
    let (c, id) = shared(pool, 2).await;
    info(&c, "?startAt=42").await;
    sqlx::query(r#"UPDATE playback_states SET "positionSeconds" = 7"#)
        .execute(&c.pool)
        .await
        .unwrap();
    let history = "SELECT count(*) FROM playback_states";
    let before: i64 = sqlx::query_scalar(history)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    let guest = token(&c, id, "g1", None).await;

    let (s, body) = open(&c, &guest, "?preRollFirst=1").await;
    assert_eq!(
        (s, body["startAtSeconds"].as_f64()),
        (201, Some(0.0)),
        "{body}"
    );
    assert!(body.get("preRoll").is_none() && body.get("edl").is_none());
    let req = &c.fake.seen("POST", "/v1/sessions")[1].body;
    let key = format!("share-{id}-g1");
    assert_eq!(
        (req["ownerId"].as_str(), req["deviceKey"].as_str()),
        (Some(key.as_str()), Some("g1"))
    );
    assert_eq!(
        req["tags"],
        json!({"username": "Night", "mediaTitle": "Clip", "mediaType": "movie"})
    );
    assert!(req.get("ownerLimit").is_none_or(Value::is_null));
    let live = c.st.presence.peek("s2").unwrap();
    assert_eq!((live.owner_key, live.user_id), (key, None));
    let after: i64 = sqlx::query_scalar(history)
        .fetch_one(&c.pool)
        .await
        .unwrap();
    assert_eq!(before, after);

    assert_eq!(open(&c, &guest, "?download=1").await.0, 403);
    let (other, other_file) = unshared(&c).await;
    let uri = format!("/api/stream/{other_file}/playback-info");
    assert_eq!(call(&c, "POST", &uri, &guest, Some(device())).await.0, 404);
    let item: i32 = sqlx::query_scalar(r#"SELECT id FROM items WHERE "mediaId" = $1 LIMIT 1"#)
        .bind(other)
        .fetch_optional(&c.pool)
        .await
        .unwrap()
        .unwrap_or(i32::MAX);
    let uri = format!("/api/items/{item}/playback-info");
    assert_eq!(call(&c, "POST", &uri, &guest, Some(device())).await.0, 404);

    let bound = token(&c, id, "g1", Some((c.file, ShareScope::Stream))).await;
    for route in ["timeline", "keyframes"] {
        let uri = format!("/api/stream/{}/{route}", c.file);
        assert_eq!(call(&c, "GET", &uri, &bound, None).await.0, 200, "{route}");
        let uri = format!("/api/stream/{other_file}/{route}");
        assert_eq!(call(&c, "GET", &uri, &guest, None).await.0, 404, "{route}");
        assert_eq!(call(&c, "GET", &uri, &bound, None).await.0, 401, "{route}");
    }
    let (s, body) = open(&c, &guest, "?burnInSubtitleId=999999").await;
    assert_eq!((s, body["burnInDropped"].as_i64()), (201, Some(999999)));

    for route in ["stream-token", "cast-info"] {
        let uri = format!("/api/share/{route}");
        let file = json!({"mediaFileId": c.file});
        assert_eq!(
            call(&c, "POST", &uri, &guest, Some(file.clone())).await.0,
            201
        );
        assert_eq!(
            call(&c, "POST", &uri, &bound, Some(file.clone())).await.0,
            401
        );
        assert_eq!(call(&c, "POST", &uri, &c.token, Some(file)).await.0, 401);
        let file = json!({"mediaFileId": other_file});
        assert_eq!(call(&c, "POST", &uri, &guest, Some(file)).await.0, 404);
    }

    fs::remove_file(c.dir.join("clip.mkv")).unwrap();
    let (s, body) = open(&c, &guest, "").await;
    assert_eq!(s, 404);
    assert!(!body.to_string().contains("clip.mkv"), "{body}");
    sqlx::query(r#"UPDATE users SET "isAdmin" = false"#)
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(open(&c, &guest, "").await.0, 401, "the right is gone");
}

#[sqlx::test(migrations = false)]
async fn max_viewers_counts_guests_and_a_guest_holds_three_sessions(pool: PgPool) {
    let (c, id) = shared(pool, 1).await;
    let one = token(&c, id, "g1", None).await;
    let two = token(&c, id, "g2", None).await;
    let (a, b) = tokio::join!(open(&c, &one, ""), open(&c, &two, ""));
    let mut got = [a.0, b.0];
    got.sort_unstable();
    assert_eq!(got, [201, 409]);
    let refused = if a.0 == 409 { &a.1 } else { &b.1 };
    assert_eq!(
        (refused["code"].as_str(), refused["limit"].as_i64()),
        (Some("share_at_capacity"), Some(1))
    );
    assert_eq!(c.st.presence.size(), 1);

    let (watching, other) = if a.0 == 201 {
        (&one, &two)
    } else {
        (&two, &one)
    };
    for _ in 0..3 {
        assert_eq!(open(&c, watching, "").await.0, 201, "the next track");
    }
    assert_eq!(c.st.presence.size(), 3);
    assert!(c.st.presence.peek("s1").is_none(), "the oldest ended");
    assert_eq!(c.fake.seen("DELETE", "/v1/sessions/s1").len(), 1);
    assert_eq!(open(&c, other, "").await.0, 409);
}

#[sqlx::test(migrations = false)]
async fn a_restored_session_keeps_its_guest(pool: PgPool) {
    let (c, id) = shared(pool, 1).await;
    let key = format!("share-{id}-g1");
    let snap = json!({
        "sessionId": "s6", "ownerId": key, "mediaFileId": c.file, "kind": "transcode",
        "client": {}, "tags": {}, "openedAtMs": 1.0, "lastBeatMs": 5000.0, "positionS": 0,
        "state": "playing", "pinned": false, "configRevision": 1, "decision": golden().0["decision"],
    });
    c.st.presence
        .restore(&serde_json::from_value(snap).unwrap());
    let two = token(&c, id, "g2", None).await;
    assert_eq!(open(&c, &two, "").await.0, 409);
    let one = token(&c, id, "g1", None).await;
    let beat = json!({"positionSeconds": 12, "state": "paused"});
    let uri = "/api/share/sessions/s6/beat";
    assert_eq!(call(&c, "PUT", uri, &two, Some(beat.clone())).await.0, 403);
    assert_eq!(
        call(&c, "PUT", uri, &one, Some(beat)).await,
        (200, json!({}))
    );
    assert_eq!(c.st.presence.peek("s6").unwrap().position, 12.0);
}

#[sqlx::test(migrations = false)]
async fn only_its_guest_beats_or_stops_a_session(pool: PgPool) {
    let (c, id) = shared(pool, 3).await;
    let one = token(&c, id, "g1", None).await;
    let two = token(&c, id, "g2", None).await;
    assert_eq!(open(&c, &one, "").await.0, 201);
    let other: i32 =
        sqlx::query_scalar(r#"INSERT INTO users (username) VALUES ('other') RETURNING id"#)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    let account = session::token(&c.st, other, "other").await;
    let stop = "/api/stream/sessions/s1";
    let beat = "/api/share/sessions/s1/beat";
    assert_eq!(call(&c, "DELETE", stop, &two, None).await.0, 403);
    assert_eq!(call(&c, "DELETE", stop, &account, None).await.0, 403);
    assert_eq!(call(&c, "PUT", beat, &two, Some(json!({}))).await.0, 403);
    assert_eq!(
        call(&c, "PUT", beat, &account, Some(json!({}))).await.0,
        401
    );
    let state = format!("/api/playback/media/{}/state", c.media);
    let body = json!({"sessionId": "s1", "positionSeconds": 3, "mediaFileId": c.file});
    assert_eq!(call(&c, "PUT", &state, &account, Some(body)).await.0, 403);
    assert_eq!(c.st.presence.size(), 1);
    assert_eq!(call(&c, "DELETE", stop, &one, None).await.0, 204);
    assert_eq!(c.st.presence.size(), 0);

    // A session whose owner the engine does not name is nobody's.
    assert_eq!(open(&c, &one, "").await.0, 201);
    let mut unknown = c.st.presence.peek("s2").unwrap();
    unknown.owner_key = String::new();
    unknown.user_id = None;
    c.st.presence.create(unknown);
    assert_eq!(
        call(&c, "DELETE", "/api/stream/sessions/s2", &account, None)
            .await
            .0,
        403
    );
    assert_eq!(
        call(&c, "DELETE", "/api/stream/sessions/s2", &one, None)
            .await
            .0,
        403
    );
    let uri = "/api/share/sessions/s2/beat";
    assert_eq!(call(&c, "PUT", uri, &one, Some(json!({}))).await.0, 403);
}

#[sqlx::test(migrations = false)]
async fn an_admin_stop_ends_the_guest(pool: PgPool) {
    let (c, id) = shared(pool, 1).await;
    let one = token(&c, id, "g1", None).await;
    assert_eq!(open(&c, &one, "").await.0, 201);
    let snap = json!({
        "sessionId": "s1", "ownerId": format!("share-{id}-g1"), "mediaFileId": c.file,
        "kind": "transcode", "client": {}, "tags": {}, "openedAtMs": 1.0, "lastBeatMs": 5000.0,
        "positionS": 0, "state": "playing", "pinned": false, "configRevision": 1,
        "decision": golden().0["decision"],
    });
    c.fake
        .script("GET", "/v1/sessions", vec![ok(json!([snap]))]);
    let (_, rows) = call(&c, "GET", "/api/system/streams", &c.token, None).await;
    assert_eq!(
        (&rows[0]["userId"], rows[0]["username"].as_str()),
        (&Value::Null, Some("Night"))
    );

    let uri = "/api/system/streams/s1/command";
    let pause = json!({"action": "pause"});
    assert_eq!(call(&c, "POST", uri, &c.token, Some(pause)).await.0, 400);
    let stop = json!({"action": "stop"});
    assert_eq!(call(&c, "POST", uri, &c.token, Some(stop)).await.0, 201);
    assert!(owners(&c).is_empty());
    assert_eq!(c.fake.seen("POST", "/v1/revoke").len(), 1);
    let (s, body) = open(&c, &one, "").await;
    assert_eq!((s, body["code"].as_str()), (409, Some("share_stopped")));
    let bound = token(&c, id, "g1", Some((c.file, ShareScope::Stream))).await;
    assert_eq!(resolve(&c, c.file, &bound, "stream").await["allow"], false);
    let two = token(&c, id, "g2", None).await;
    assert_eq!(open(&c, &two, "").await.0, 201, "the place is free");
}

#[sqlx::test(migrations = false)]
async fn ending_a_share_revokes_its_live_guests(pool: PgPool) {
    let (c, id) = shared(pool, 2).await;
    for g in ["g1", "g2"] {
        let t = token(&c, id, g, None).await;
        assert_eq!(open(&c, &t, "").await.0, 201);
    }
    info(&c, "").await;
    revoke_share(&c.st, id).await;
    assert_eq!(owners(&c), [c.user.to_string()], "the account plays on");
    let revoked: Vec<Value> = c
        .fake
        .seen("POST", "/v1/revoke")
        .into_iter()
        .map(|r| r.body["ownerId"].clone())
        .collect();
    assert_eq!(
        revoked,
        [format!("share-{id}-g1"), format!("share-{id}-g2")]
    );
}

async fn ask(c: &Ctx, body: Value) -> Value {
    let (status, answer) = call(
        c,
        "POST",
        "/engine/resolve",
        c.st.engine.host_token(),
        Some(body),
    )
    .await;
    assert_eq!(status, 200, "{answer}");
    answer
}

async fn resolve(c: &Ctx, file: i32, token: &str, purpose: &str) -> Value {
    ask(
        c,
        json!({"mediaId": file, "credential": token, "purpose": purpose}),
    )
    .await
}

#[sqlx::test(migrations = false)]
async fn the_engine_resolves_a_bound_share_token_for_its_file_only(pool: PgPool) {
    let (c, id) = shared(pool, 2).await;
    let (_, other_file) = unshared(&c).await;
    let bound = token(&c, id, "g1", Some((c.file, ShareScope::Stream))).await;
    let stream = resolve(&c, c.file, &bound, "stream").await;
    assert_eq!(
        (stream["allow"].as_bool(), stream["ownerId"].as_str()),
        (Some(true), Some(format!("share-{id}-g1").as_str()))
    );
    assert!(stream["ttlS"].as_f64().unwrap() <= 30.0);
    assert!(stream.get("rateBps").is_none() && stream.get("maxConcurrent").is_none());
    assert_eq!(resolve(&c, c.file, &bound, "sprite").await["allow"], true);
    let denied = json!({"allow": false, "ttlS": 30.0});
    for purpose in ["download", "probe", "live"] {
        assert_eq!(
            resolve(&c, c.file, &bound, purpose).await,
            denied,
            "{purpose}"
        );
    }
    assert_eq!(resolve(&c, other_file, &bound, "stream").await, denied);
    let cookie = json!({"mediaId": c.file, "credential": format!("fliks_access={bound}"),
        "credentialSource": "cookie", "purpose": "stream"});
    assert_eq!(ask(&c, cookie).await["allow"], false);
    let unbound = token(&c, id, "g1", None).await;
    assert_eq!(resolve(&c, c.file, &unbound, "stream").await, denied);
    let foreign = token(&c, id, "g1", Some((c.file, ShareScope::Cast))).await;
    sqlx::query(r#"UPDATE shares SET stamp = 'new'"#)
        .execute(&c.pool)
        .await
        .unwrap();
    assert_eq!(
        resolve(&c, c.file, &foreign, "stream").await,
        denied,
        "a new link"
    );
}

#[sqlx::test(migrations = false)]
async fn a_subtitle_needs_its_file_or_the_whole_title(pool: PgPool) {
    let (c, id) = shared(pool, 2).await;
    let (other, other_file) = unshared(&c).await;
    fs::create_dir(c.dir.join("Clip")).unwrap();
    fs::write(c.dir.join("Clip/en.srt"), b"x").unwrap();
    sqlx::query(r#"UPDATE media SET "folderName" = 'Clip'"#)
        .execute(&c.pool)
        .await
        .unwrap();
    let sub = async |media: i32, file: Option<i32>| -> i32 {
        sqlx::query_scalar(
            r#"INSERT INTO subtitle_files ("mediaId", "mediaFileId", language, status, "providerType", "filePath")
               VALUES ($1, $2, 'en', 'downloaded', 'disk', 'Clip/en.srt') RETURNING id"#,
        )
        .bind(media)
        .bind(file)
        .fetch_one(&c.pool)
        .await
        .unwrap()
    };
    let own = sub(c.media, Some(c.file)).await;
    let loose = sub(c.media, None).await;
    let foreign = sub(other, Some(other_file)).await;
    let bound = token(&c, id, "g1", Some((c.file, ShareScope::Stream))).await;
    let allowed = async |subtitle: i32| {
        let body = json!({"mediaId": c.file, "credential": bound, "purpose": "subtitle", "subtitleId": subtitle});
        ask(&c, body).await["allow"].as_bool().unwrap()
    };
    assert_eq!(
        (
            allowed(own).await,
            allowed(loose).await,
            allowed(foreign).await
        ),
        (true, true, false)
    );
    // The same item shared alone: a subtitle with no file belongs to the whole title.
    sqlx::query(
        r#"UPDATE share_targets SET "itemId" = (SELECT "itemId" FROM item_parts WHERE "mediaFileId" = $1)"#,
    )
    .bind(c.file)
    .execute(&c.pool)
    .await
    .unwrap();
    assert_eq!((allowed(own).await, allowed(loose).await), (true, false));
}
