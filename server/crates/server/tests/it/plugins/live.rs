//! Live plays pushed to a plugin (`plugins.md` rule 86) and the watchlist calls (rule 87).
use super::harness::*;
use super::watched::{done, seed, setup, test_call};
use serde_json::{Value, json};
use std::time::Duration;

/// The payloads of the `playback.*` events the fixture logged for session `sid`, oldest first.
fn heard(sid: &str) -> Vec<Value> {
    let mut all = fliks_server::system::logs::query("", "event playback.", None);
    all.reverse();
    all.iter()
        .filter_map(|e| {
            let (_, json) = e.message.split_once("event playback.")?.1.split_once(' ')?;
            serde_json::from_str::<Value>(json).ok()
        })
        .filter(|v| v["sessionId"] == sid)
        .collect()
}

/// A session of `user` that plays `item`, then stops at 60 s.
fn play(h: &H, sid: &str, user: i32, item: i32) {
    let beat = |state: &str, at: f64| {
        h.st.presence.heartbeat(
            sid,
            &fliks_server::presence::Beat {
                item_id: Some(item),
                position: Some(at),
                duration: Some(Some(100.0)),
                state: Some(serde_json::from_value(json!(state)).unwrap()),
                ..Default::default()
            },
        )
    };
    h.st.presence
        .create(crate::heartbeat::live_session(sid, user));
    beat("playing", 5.0);
    beat("paused", 60.0);
    h.st.presence.stop(sid);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_plays_reach_only_the_plugins_the_user_linked() {
    let Some((s, h)) = setup("live", &["config:rw", "playback:live"]).await else {
        return;
    };
    seed(&s.pool).await;
    play(&h, "live-unlinked", 102, 21);
    play(&h, "live-disabled", 103, 21);
    play(&h, "live-linked", 101, 21);
    until("the stop", Duration::from_secs(10), async || {
        heard("live-linked").len() == 3
    })
    .await;
    let got = heard("live-linked");
    let types: Vec<_> = got.iter().map(|v| v["type"].clone()).collect();
    assert_eq!(
        types,
        ["playback.started", "playback.paused", "playback.stopped"]
    );
    let mut last = got[2].clone();
    assert!(last["atMs"].as_i64().is_some_and(|t| t > 0));
    last["atMs"] = json!(0);
    assert_eq!(
        last,
        json!({"type": "playback.stopped", "userId": 101, "sessionId": "live-linked", "kind": "series",
               "ids": [{"provider": "tmdb", "value": "1396"}, {"provider": "tvdb", "value": "81189"}],
               "itemIds": [{"provider": "tmdb", "value": "5001"}],
               "unit": {"group": 1, "number": 1.0, "label": null},
               "positionSeconds": 60.0, "durationSeconds": 100.0, "completed": false, "atMs": 0})
    );
    assert!(heard("live-unlinked").is_empty() && heard("live-disabled").is_empty());
    done(s, h).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_plays_need_their_scope() {
    let Some((s, h)) = setup(
        "livescope",
        &["config:rw", "events:receive", "watched:read"],
    )
    .await
    else {
        return;
    };
    seed(&s.pool).await;
    play(&h, "live-noscope", 101, 1);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(heard("live-noscope").is_empty());
    done(s, h).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_watchlist_is_mirrored_and_a_missing_title_is_asked_for_as_the_user() {
    let Some((s, h)) = setup("watchlist", &["config:rw", "watchlist:write"]).await else {
        return;
    };
    seed(&s.pool).await;
    sqlx::raw_sql(
        r#"INSERT INTO media_files (id, "relativePath", size, quality, "mediaId", "folderId")
             SELECT n, 'f' || n, 1, 'q', 11, (SELECT min(id) FROM library_folders) FROM unnest(ARRAY[21, 22]) n;
           INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version) VALUES (21, 21, 11, 1), (22, 22, 11, 1);
           INSERT INTO playback_states ("userId", "itemId", "positionSeconds", completed, "lastPlayedAt")
             VALUES (101, 21, 0, true, now());
           INSERT INTO roles (id, name, permissions) VALUES (900, 'asker', '["media.read","requests.create"]');
           UPDATE users SET "roleId" = 900 WHERE id = 101"#,
    )
    .execute(&s.pool)
    .await
    .unwrap();
    let set = async |user: &str, titles: &str| {
        test_call(&h, "watchlist/set", &[("user", user), ("titles", titles)]).await
    };
    let listed = async || -> Vec<i32> {
        sqlx::query_scalar(
            r#"SELECT i."itemId" FROM playlist_items i JOIN playlists p ON p.id = i."playlistId"
               WHERE p."ownerId" = 101 AND p.name = 'My list' ORDER BY i.position"#,
        )
        .fetch_all(&s.pool)
        .await
        .unwrap()
    };
    let r = set("101", "series:tvdb:81189,movie:tmdb:777,movie:tmdb:603").await;
    assert_eq!(r["ok"], json!([true, false, true]), "{r}");
    assert_eq!(listed().await, [22, 1], "the next episode, then the movie");
    let r = set("101", "movie:tmdb:603").await;
    assert_eq!(r["ok"], json!([true]), "{r}");
    assert_eq!(listed().await, [1], "a title taken off the list leaves");
    let r = set("102", "movie:tmdb:603").await;
    assert_eq!(r["error"], "ERR_DENIED", "{r}");
    let r = set("101", "album:musicbrainz:x").await;
    assert_eq!(r["error"], "ERR_VALIDATION", "{r}");

    let ask = async |user: &str, title: &str| {
        test_call(&h, "watchlist/request", &[("user", user), ("title", title)]).await
    };
    for (user, title, want) in [
        ("101", "movie:tmdb:603", "Already"),
        ("101", "movie:tmdb:777", "Requested"),
        ("101", "movie:tmdb:777", "Already"),
        ("104", "movie:tmdb:778", "Refused"),
    ] {
        let r = ask(user, title).await;
        assert!(
            r["ok"].as_str().is_some_and(|o| o.ends_with(want)),
            "{user} {title}: {r}"
        );
    }
    let made: Vec<(i32, String)> = sqlx::query_as(r#"SELECT "userId", status::text FROM requests"#)
        .fetch_all(&s.pool)
        .await
        .unwrap();
    assert_eq!(made, [(101, "pending".to_owned())]);
    let r = ask("101", "movie:imdb:tt9").await;
    assert_eq!(r["error"], "ERR_VALIDATION", "no tmdb id: {r}");
    done(s, h).await;
}
