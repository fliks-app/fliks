use super::*;
use crate::config::Config;
use crate::libraries::Visibility;
use sqlx::PgPool;

async fn state(pool: &PgPool) -> AppState {
    crate::db::migrate(pool).await.unwrap();
    let cfg = Config::from_lookup(|_| None);
    AppState::new(pool.clone(), cfg, "0123456789abcdef0123456789abcdef")
}

async fn user(pool: &PgPool, name: &str, sync: bool, kinds: Option<&[&str]>) -> i32 {
    sqlx::query_scalar(
        r#"INSERT INTO users (username, "sessionSync", "sessionKinds") VALUES ($1, $2, $3::text[]) RETURNING id"#,
    )
    .bind(name)
    .bind(sync)
    .bind(kinds)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// An item whose media holds the files 1, 7 and 8 the tests name.
async fn item(pool: &PgPool) -> i32 {
    let item: i32 = sqlx::query_scalar(
        r#"WITH m AS (INSERT INTO media (title, type) VALUES ('placeholder', 'movie') RETURNING id),
                e AS (INSERT INTO editions ("mediaId", family) SELECT id, 'video' FROM m RETURNING id, "mediaId")
           INSERT INTO items ("mediaId", "editionId") SELECT "mediaId", id FROM e RETURNING id"#,
    )
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"WITH l AS (INSERT INTO libraries (name, "mediaTypes") VALUES ('L' || $1::text, '["movie"]') RETURNING id),
                f AS (INSERT INTO library_folders ("libraryId", path) SELECT id, '/m' || $1::text FROM l RETURNING id)
           INSERT INTO media_files (id, "mediaId", "folderId", "relativePath", size, quality)
           SELECT n, (SELECT "mediaId" FROM items WHERE id = $1), (SELECT id FROM f), n || '.mkv', 1, 'HD'
           FROM unnest(ARRAY[1, 7, 8]) n ON CONFLICT (id) DO NOTHING"#,
    )
    .bind(item)
    .execute(pool)
    .await
    .unwrap();
    item
}

fn beat(account: i32, sid: &str, target: &str, item: i32) -> BeatIn {
    BeatIn {
        account,
        hub_user: account,
        sid: sid.into(),
        connection: None,
        owner: Owner {
            target_id: Some(target.into()),
            device_name: Some(format!("device {target}")),
            form_factor: None,
        },
        kind: MediaKind::Movie,
        item,
        file: None,
        state: State::Playing,
        position: 10.0,
        duration: Some(100.0),
        queue: None,
    }
}

/// A presence entry that beat just now, so a read finds the owner alive.
fn alive(st: &AppState, sid: &str) {
    use crate::{events::event::PlayState, presence::LiveSession};
    use fliks_engine_core::api::SessionKind;
    st.presence.create(LiveSession {
        session_id: sid.into(),
        owner_key: String::new(),
        user_id: None,
        username: None,
        media_file_id: 1,
        media_title: None,
        media_type: Some("movie".into()),
        poster_url: None,
        fanart_url: None,
        profile_hash: None,
        quality: None,
        qualities: None,
        attributed_user_id: None,
        autoplay_blocked: false,
        has_next: false,
        kind: SessionKind::Directplay,
        device_label: None,
        system_name: None,
        app_version: None,
        sse_connection_id: None,
        owner: None,
        started_at: now_ms(),
        last_beat: now_ms(),
        position: 0.0,
        state: PlayState::Playing,
        episode_label: None,
        item_id: None,
        media_id: None,
        episode_id: None,
        duration: None,
        play: None,
        supports_volume: None,
        subtitle_id: None,
        audio_track_index: None,
        subtitle_track_index: None,
        volume: None,
        muted: None,
        playback_rate: 1.0,
        stem_mode: None,
        vocal_level: None,
        pitch: None,
        stems_available: None,
        karaoke_stage: None,
        karaoke_hold: None,
        can_shift_key: None,
        queue: None,
        audio_plan: None,
        source_fps: None,
        bitrate_by_quality: None,
        hdr_ladder: false,
        transcode_reasons: vec![],
        client_tonemap: false,
    });
}

async fn row(st: &AppState, user: i32) -> Option<Row> {
    st.account_sessions.get(st, user).await
}

#[sqlx::test(migrations = false)]
async fn concurrent_claims_leave_one_owner_and_one_superseded(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let sessions = &st.account_sessions;
    let (a, b) = tokio::join!(
        sessions.beat(&st, beat(u, "s1", "tA", i)),
        sessions.beat(&st, beat(u, "s2", "tB", i)),
    );
    assert_eq!((a, b), (Verdict::Current, Verdict::Current));
    let owner = row(&st, u).await.unwrap();
    assert_eq!(owner.epoch, 2, "the second claim is a change of owner");
    let (winner, loser, target) = match owner.session_id.as_str() {
        "s1" => ("s1", "s2", "tA"),
        _ => ("s2", "s1", "tB"),
    };
    assert_eq!(owner.owner.target_id.as_deref(), Some(target));
    let late = |sid: &str, t: &str| beat(u, sid, t, i);
    let lost_target = if loser == "s1" { "tA" } else { "tB" };
    assert_eq!(
        sessions.beat(&st, late(loser, lost_target)).await,
        Verdict::Superseded
    );
    assert_eq!(
        sessions.beat(&st, late(winner, target)).await,
        Verdict::Current
    );
}

#[sqlx::test(migrations = false)]
async fn a_replaced_session_of_the_same_device_keeps_the_epoch_and_is_not_superseded(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    s.beat(&st, beat(u, "s2", "tA", i)).await;
    let r = row(&st, u).await.unwrap();
    assert_eq!((r.epoch, r.session_id.as_str()), (1, "s2"));
    assert_eq!(s.beat(&st, beat(u, "s1", "tA", i)).await, Verdict::Ignored);
}

#[sqlx::test(migrations = false)]
async fn a_reload_moves_the_row_to_the_new_sid_without_parking_it(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    assert!(s.replacing(u, "s1").await);
    s.ended(&st, "s1").await;
    s.sweep(&st).await;
    let r = row(&st, u).await.unwrap();
    assert_eq!(
        r.state,
        State::Playing,
        "the replaced sid's end and silence park nothing"
    );
    s.replaced(&st, u, "s1", "s2").await;
    alive(&st, "s2");
    s.sweep(&st).await;
    let r = row(&st, u).await.unwrap();
    assert_eq!(
        (r.session_id.as_str(), r.state, r.epoch),
        ("s2", State::Playing, 1)
    );
    assert_eq!(s.beat(&st, beat(u, "s2", "tA", i)).await, Verdict::Current);
    assert_eq!(s.beat(&st, beat(u, "s1", "tA", i)).await, Verdict::Ignored);
}

#[sqlx::test(migrations = false)]
async fn a_failed_replacement_leaves_the_row_to_the_usual_rules(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    assert!(s.replacing(u, "s1").await);
    s.replace_failed("s1").await;
    s.ended(&st, "s1").await;
    assert_eq!(row(&st, u).await.unwrap().state, State::Parked);
}

#[sqlx::test(migrations = false)]
async fn only_the_sid_of_the_accounts_live_row_is_replaced(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let v = user(&pool, "b", true, None).await;
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    assert!(!s.replacing(v, "s1").await, "another account's sid");
    assert!(!s.replacing(u, "nope").await, "a sid that never claimed");
}

#[sqlx::test(migrations = false)]
async fn the_option_off_or_another_kind_or_no_target_leaves_no_row(pool: PgPool) {
    let st = state(&pool).await;
    let i = item(&pool).await;
    let off = user(&pool, "off", false, None).await;
    let music = user(&pool, "music", true, Some(&["album"])).await;
    let any = user(&pool, "any", true, None).await;
    let s = &st.account_sessions;
    assert_eq!(s.beat(&st, beat(off, "a", "t", i)).await, Verdict::Ignored);
    assert_eq!(
        s.beat(&st, beat(music, "b", "t", i)).await,
        Verdict::Ignored
    );
    let mut no_target = beat(any, "c", "t", i);
    no_target.owner.target_id = None;
    assert_eq!(s.beat(&st, no_target).await, Verdict::Ignored);
    for u in [off, music, any] {
        assert!(row(&st, u).await.is_none());
    }
    let mut album = beat(music, "d", "t", i);
    album.kind = MediaKind::Album;
    assert_eq!(s.beat(&st, album).await, Verdict::Current);
}

#[sqlx::test(migrations = false)]
async fn a_shared_device_parks_the_row_of_the_account_it_was_playing_for(pool: PgPool) {
    let st = state(&pool).await;
    let i = item(&pool).await;
    let (a, b) = (
        user(&pool, "a", true, None).await,
        user(&pool, "b", true, None).await,
    );
    let s = &st.account_sessions;
    alive(&st, "s2");
    s.beat(&st, beat(a, "s1", "tv", i)).await;
    s.beat(&st, beat(b, "s2", "tv", i)).await;
    assert_eq!(row(&st, a).await.unwrap().state, State::Parked);
    assert_eq!(row(&st, b).await.unwrap().state, State::Playing);
}

#[sqlx::test(migrations = false)]
async fn the_sweep_parks_a_silent_owner_and_drops_a_parked_row_after_a_day(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    s.sweep(&st).await;
    let parked = row(&st, u).await.unwrap();
    assert_eq!((parked.state, parked.position), (State::Parked, 10.0));
    s.0.lock().await.rows.get_mut(&u).unwrap().row.updated_at =
        Utc::now() - chrono::Duration::hours(25);
    s.sweep(&st).await;
    assert!(row(&st, u).await.is_none());
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM account_sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 0);
}

#[sqlx::test(migrations = false)]
async fn a_restart_parks_every_stored_row(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    st.account_sessions.beat(&st, beat(u, "s1", "tA", i)).await;
    let fresh = AccountSessions::default();
    fresh.load(&st).await.unwrap();
    let r = fresh.get(&st, u).await.unwrap();
    assert_eq!((r.state, r.epoch), (State::Parked, 1));
}

#[sqlx::test(migrations = false)]
async fn completion_keeps_the_playing_row_until_it_stops_and_the_sid_never_claims_again(
    pool: PgPool,
) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    alive(&st, "s1");
    s.complete(&st, u, "s1").await;
    assert!(store::all(&st.db).await.unwrap().is_empty());
    let mut later = beat(u, "s1", "tA", i);
    later.position = 80.0;
    assert_eq!(s.beat(&st, later).await, Verdict::Current);
    assert_eq!(row(&st, u).await.map(|r| r.position), Some(80.0));
    assert!(store::all(&st.db).await.unwrap().is_empty());
    s.ended(&st, "s1").await;
    assert!(row(&st, u).await.is_none());
    assert_eq!(s.beat(&st, beat(u, "s1", "tA", i)).await, Verdict::Ignored);
    assert!(row(&st, u).await.is_none());
}

#[sqlx::test(migrations = false)]
async fn a_beat_of_another_item_stores_the_row_after_a_completion(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let next = item(&pool).await;
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    s.complete(&st, u, "s1").await;
    s.replaced(&st, u, "s1", "s2").await;
    s.beat(&st, beat(u, "s2", "tA", next)).await;
    let stored = store::all(&st.db).await.unwrap();
    assert_eq!(stored.iter().map(|r| r.item_id).collect::<Vec<_>>(), [next]);
}

#[sqlx::test(migrations = false)]
async fn completion_removes_a_parked_row_at_once(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    s.ended(&st, "s1").await;
    s.complete(&st, u, "s1").await;
    assert!(row(&st, u).await.is_none());
}

#[sqlx::test(migrations = false)]
async fn only_a_parked_row_can_be_dismissed(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    assert!(s.dismiss(&st, u).await.is_ok(), "no row is a no-op");
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    alive(&st, "s1");
    assert!(s.dismiss(&st, u).await.is_err());
    s.ended(&st, "s1").await;
    assert!(s.dismiss(&st, u).await.is_ok());
    assert!(row(&st, u).await.is_none());
}

#[sqlx::test(migrations = false)]
async fn a_parked_owner_that_beats_again_resumes_and_a_new_beat_keeps_the_queue(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    let mut first = beat(u, "s1", "tA", i);
    first.queue = Some(QueueState {
        item_ids: vec![1, 2, 3],
        index: 1,
        shuffle: true,
        repeat: Repeat::All,
        fade_out: 0.0,
    });
    s.beat(&st, first).await;
    s.sweep(&st).await;
    assert_eq!(row(&st, u).await.unwrap().state, State::Parked);
    alive(&st, "s1");
    assert_eq!(s.beat(&st, beat(u, "s1", "tA", i)).await, Verdict::Current);
    let r = row(&st, u).await.unwrap();
    assert_eq!(r.state, State::Playing);
    assert_eq!(
        r.queue.unwrap().item_ids,
        [1, 2, 3],
        "an absent queue is kept"
    );
}

#[sqlx::test(migrations = false)]
async fn a_revived_session_of_a_device_that_lost_the_screen_stays_superseded(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    s.ended(&st, "s1").await;
    assert_eq!(s.beat(&st, beat(u, "s2", "tB", i)).await, Verdict::Current);
    assert_eq!(
        s.beat(&st, beat(u, "s1", "tA", i)).await,
        Verdict::Superseded
    );
    assert!(s.is_superseded("s1").await);
    assert_eq!(row(&st, u).await.unwrap().session_id, "s2");
    s.0.lock().await.claimed.get_mut("s1").unwrap().ended_at = Some(0);
    s.sweep(&st).await;
    assert!(
        !s.is_superseded("s1").await,
        "forgotten past the revive window"
    );
}

#[sqlx::test(migrations = false)]
async fn an_out_of_scope_sid_reads_the_preference_once_until_it_ends(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", false, None).await, item(&pool).await);
    let s = &st.account_sessions;
    assert_eq!(s.beat(&st, beat(u, "s1", "tA", i)).await, Verdict::Ignored);
    sqlx::query(r#"UPDATE users SET "sessionSync" = true WHERE id = $1"#)
        .bind(u)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(s.beat(&st, beat(u, "s1", "tA", i)).await, Verdict::Ignored);
    s.ended(&st, "s1").await;
    assert_eq!(s.beat(&st, beat(u, "s1", "tA", i)).await, Verdict::Current);
}

#[test]
fn a_beat_queue_is_taken_only_when_well_formed() {
    let q = |v: serde_json::Value| QueueState::from_beat(&v);
    let ok = q(serde_json::json!({"itemIds": [4, 5], "index": 1, "repeat": "one"})).unwrap();
    assert_eq!((ok.index, ok.shuffle, ok.repeat), (1, false, Repeat::One));
    assert!(q(serde_json::json!({"itemIds": [4], "index": 1})).is_none());
    assert!(q(serde_json::json!({"itemIds": [4], "index": -1})).is_none());
    assert!(q(serde_json::json!({"itemIds": [4], "index": 0, "repeat": "x"})).is_none());
    assert!(q(serde_json::json!({"itemIds": vec![1; 501], "index": 0})).is_none());
    assert!(q(serde_json::json!("queue")).is_none());
    let faded = q(serde_json::json!({"itemIds": [4, 5], "index": 0, "fadeOut": 6.0})).unwrap();
    assert_eq!(faded.fade_out, 6.0);
    assert!(q(serde_json::json!({"itemIds": [4, 5], "index": 0, "fadeOut": 13.0})).is_none());
}

fn reading(account: i32, item: i32, progression: f64) -> ReadingIn {
    ReadingIn {
        account,
        owner: Owner {
            target_id: Some("tA".into()),
            device_name: Some("device tA".into()),
            form_factor: None,
        },
        kind: MediaKind::Movie,
        item,
        file: 1,
        progression,
    }
}

#[sqlx::test]
async fn a_reader_save_parks_a_row_without_bumping_the_epoch_and_never_replaces_a_live_one(
    pool: PgPool,
) {
    let st = state(&pool).await;
    let s = &st.account_sessions;
    let u = user(&pool, "u", true, None).await;
    let i = item(&pool).await;
    s.reading(&st, reading(u, i, 0.2)).await;
    s.reading(&st, reading(u, i, 0.4)).await;
    let r = row(&st, u).await.unwrap();
    assert_eq!((r.state, r.epoch, r.position), (State::Parked, 1, 0.4));
    s.complete_reading(&st, u, i).await;
    assert!(row(&st, u).await.is_none());
    alive(&st, "s1");
    s.beat(&st, beat(u, "s1", "tB", i)).await;
    s.reading(&st, reading(u, i, 0.9)).await;
    let r = row(&st, u).await.unwrap();
    assert_eq!((r.session_id.as_str(), r.state), ("s1", State::Playing));
}

#[sqlx::test]
async fn a_reader_save_out_of_scope_leaves_no_row(pool: PgPool) {
    let st = state(&pool).await;
    let off = user(&pool, "off", false, None).await;
    let other = user(&pool, "other", true, Some(&["book"])).await;
    let i = item(&pool).await;
    st.account_sessions.reading(&st, reading(off, i, 0.5)).await;
    st.account_sessions
        .reading(&st, reading(other, i, 0.5))
        .await;
    assert!(row(&st, off).await.is_none() && row(&st, other).await.is_none());
}

fn queued(ids: Vec<i64>) -> Option<QueueState> {
    Some(QueueState {
        item_ids: ids,
        index: 0,
        shuffle: false,
        repeat: Repeat::Off,
        fade_out: 0.0,
    })
}

#[sqlx::test(migrations = false)]
async fn a_same_owner_claim_keeps_the_queue_only_when_it_holds_the_item(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    let mut first = beat(u, "s1", "tA", i);
    first.queue = queued(vec![i64::from(i), 99]);
    s.beat(&st, first).await;
    s.beat(&st, beat(u, "s2", "tA", i)).await;
    assert_eq!(row(&st, u).await.unwrap().queue.unwrap().item_ids.len(), 2);
    let other = item(&pool).await;
    s.beat(&st, beat(u, "s3", "tA", other)).await;
    assert!(row(&st, u).await.unwrap().queue.is_none());
}

#[sqlx::test(migrations = false)]
async fn boot_rebuilds_the_claims_from_the_rows(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    st.account_sessions.beat(&st, beat(u, "s1", "tA", i)).await;
    let fresh = AccountSessions::default();
    fresh.load(&st).await.unwrap();
    assert_eq!(
        fresh.beat(&st, beat(u, "s2", "tB", i)).await,
        Verdict::Current
    );
    assert_eq!(
        fresh.beat(&st, beat(u, "s1", "tA", i)).await,
        Verdict::Superseded
    );
    assert!(fresh.is_superseded("s1").await);
}

#[sqlx::test(migrations = false)]
async fn a_sid_is_judged_on_the_account_it_claimed_for(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let other = user(&pool, "b", true, None).await;
    let s = &st.account_sessions;
    let attributed = |sid, target| BeatIn {
        hub_user: other,
        ..beat(u, sid, target, i)
    };
    s.beat(&st, attributed("s1", "tA")).await;
    assert!(
        !s.is_superseded("s1").await,
        "the current owner is not superseded"
    );
    s.beat(&st, attributed("s2", "tB")).await;
    assert!(s.is_superseded("s1").await);
    assert_eq!(s.item_of("s1").await, Some(i));
    assert!(!s.is_superseded("unknown").await);
}

#[sqlx::test(migrations = false)]
async fn a_beat_without_a_target_keeps_the_stored_owner_whole(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    let mut b = beat(u, "s1", "tA", i);
    b.owner = Owner {
        target_id: None,
        device_name: Some("other".into()),
        form_factor: Some("tv".into()),
    };
    s.beat(&st, b).await;
    let r = row(&st, u).await.unwrap();
    assert_eq!(r.owner.target_id.as_deref(), Some("tA"));
    assert_eq!(r.owner.device_name.as_deref(), Some("device tA"));
    assert_eq!(r.owner.form_factor, None);
}

#[sqlx::test(migrations = false)]
async fn forget_and_unfile_leave_a_row_that_was_replaced_meanwhile(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let other = item(&pool).await;
    let s = &st.account_sessions;
    let mut b = beat(u, "s1", "tA", i);
    b.file = Some(7);
    s.beat(&st, b).await;
    s.unfile(u, "s1", 8).await;
    assert_eq!(row(&st, u).await.unwrap().media_file_id, Some(7));
    s.unfile(u, "s1", 7).await;
    assert_eq!(row(&st, u).await.unwrap().media_file_id, None);
    s.forget(u, "s1", other).await;
    assert!(row(&st, u).await.is_some());
    s.forget(u, "s1", i).await;
    assert!(row(&st, u).await.is_none());
}

#[sqlx::test(migrations = false)]
async fn a_video_sid_beating_after_a_reader_save_claims_normally(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    s.ended(&st, "s1").await;
    s.reading(&st, reading(u, i, 0.3)).await;
    assert_eq!(row(&st, u).await.unwrap().session_id, format!("reader:{i}"));
    assert!(!s.is_superseded("s1").await);
    assert_eq!(s.beat(&st, beat(u, "s1", "tA", i)).await, Verdict::Current);
    assert_eq!(row(&st, u).await.unwrap().session_id, "s1");
}

#[sqlx::test(migrations = false)]
async fn a_revived_superseded_sid_stays_superseded_after_a_reader_save(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    s.ended(&st, "s1").await;
    assert_eq!(s.beat(&st, beat(u, "s2", "tB", i)).await, Verdict::Current);
    s.ended(&st, "s2").await;
    let mut r = reading(u, i, 0.3);
    r.owner.target_id = Some("tC".into());
    s.reading(&st, r).await;
    assert_eq!(row(&st, u).await.unwrap().session_id, format!("reader:{i}"));
    assert!(s.is_superseded("s1").await);
    assert_eq!(
        s.beat(&st, beat(u, "s1", "tA", i)).await,
        Verdict::Superseded
    );
    assert!(!s.is_superseded("s2").await, "the replaced row's own sid");
    assert_eq!(s.beat(&st, beat(u, "s2", "tB", i)).await, Verdict::Current);
}

#[sqlx::test(migrations = false)]
async fn a_reader_save_of_the_same_owner_is_stored_only_every_30_seconds(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.reading(&st, reading(u, i, 0.2)).await;
    s.reading(&st, reading(u, i, 0.4)).await;
    assert_eq!(row(&st, u).await.unwrap().position, 0.4);
    assert_eq!(s.0.lock().await.rows[&u].persisted_pos, 0.2);
    s.0.lock().await.rows.get_mut(&u).unwrap().persisted_at = 0;
    s.reading(&st, reading(u, i, 0.6)).await;
    assert_eq!(s.0.lock().await.rows[&u].persisted_pos, 0.6);
}

#[sqlx::test(migrations = false)]
async fn the_sweep_stamps_a_claim_without_presence(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    s.sweep(&st).await;
    assert!(s.0.lock().await.claimed["s1"].ended_at.is_some());
}

#[test]
fn a_claim_of_the_target_settles_its_transfer_record_by_device() {
    let mut g = Inner::default();
    g.handoffs
        .insert((1, device_id_of("dev#tab").to_owned()), 2_000);
    g.settle_handoff(2, Some("dev#native"));
    g.settle_handoff(1, None);
    assert_eq!(g.handoffs.len(), 1, "another account or no target");
    g.settle_handoff(1, Some("dev#native"));
    assert!(g.handoffs.is_empty());
}

#[sqlx::test(migrations = false)]
async fn an_expected_transfer_lapses_with_the_next_record(pool: PgPool) {
    let st = state(&pool).await;
    let s = &st.account_sessions;
    s.0.lock().await.handoffs.insert((1, "old".into()), 0);
    s.expect_handoff(&st, 1, "tB").await;
    let g = s.0.lock().await;
    assert_eq!(
        g.handoffs.keys().collect::<Vec<_>>(),
        [&(1, "tB".to_owned())]
    );
}

#[sqlx::test(migrations = false)]
async fn a_reload_of_the_owning_device_keeps_the_epoch_and_supersedes_nothing(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "dev#old", i)).await;
    s.beat(&st, beat(u, "s2", "dev#new", i)).await;
    let r = row(&st, u).await.unwrap();
    assert_eq!((r.epoch, r.session_id.as_str()), (1, "s2"));
    assert_eq!(
        s.beat(&st, beat(u, "s1", "dev#old", i)).await,
        Verdict::Ignored
    );
    s.beat(&st, beat(u, "s3", "other#tab", i)).await;
    assert_eq!(row(&st, u).await.unwrap().epoch, 2);
}

#[sqlx::test(migrations = false)]
async fn a_lapsed_transfer_record_goes_with_the_sweep(pool: PgPool) {
    let st = state(&pool).await;
    let u = user(&pool, "a", true, None).await;
    let s = &st.account_sessions;
    s.expect_handoff(&st, u, "tB").await;
    s.sweep(&st).await;
    assert_eq!(s.0.lock().await.handoffs.len(), 1, "still inside the TTL");
    s.0.lock().await.handoffs.values_mut().for_each(|h| *h = 0);
    s.sweep(&st).await;
    assert!(s.0.lock().await.handoffs.is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_second_tab_of_the_owning_device_supersedes_the_first_while_it_beats(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "dev#a", i)).await;
    alive(&st, "s1");
    s.beat(&st, beat(u, "s2", "dev#b", i)).await;
    let r = row(&st, u).await.unwrap();
    assert_eq!((r.epoch, r.session_id.as_str()), (2, "s2"));
    assert_eq!(
        s.beat(&st, beat(u, "s1", "dev#a", i)).await,
        Verdict::Superseded
    );
}

#[sqlx::test(migrations = false)]
async fn a_devices_native_face_and_its_web_layer_are_one_owner(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    let identity = |t: &str| crate::events::Identity {
        target_id: Some(t.into()),
        ..Default::default()
    };
    let _tab = st.hub.connect_session(u, None, identity("dev#tab"));
    st.hub
        .register_polled_target(u, identity("dev#native"), None);
    s.beat(&st, beat(u, "s1", "dev#tab", i)).await;
    s.beat(&st, beat(u, "s2", "dev#native", i)).await;
    let r = row(&st, u).await.unwrap();
    assert_eq!((r.epoch, r.session_id.as_str()), (1, "s2"));
    assert_eq!(
        s.beat(&st, beat(u, "s1", "dev#tab", i)).await,
        Verdict::Ignored
    );
    s.beat(&st, beat(u, "s3", "dev#tab", i)).await;
    let r = row(&st, u).await.unwrap();
    assert_eq!((r.epoch, r.session_id.as_str()), (1, "s3"));
    assert_eq!(
        s.beat(&st, beat(u, "s2", "dev#native", i)).await,
        Verdict::Ignored
    );
}

#[sqlx::test(migrations = false)]
async fn a_claim_keeps_the_queue_only_for_the_same_owner(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    let mut first = beat(u, "s1", "dev#a", i);
    first.queue = Some(QueueState {
        item_ids: vec![i64::from(i)],
        index: 0,
        shuffle: false,
        repeat: Repeat::Off,
        fade_out: 0.0,
    });
    s.beat(&st, first).await;
    alive(&st, "s1");
    s.beat(&st, beat(u, "s2", "dev#a", i)).await;
    alive(&st, "s2");
    assert!(row(&st, u).await.unwrap().queue.is_some());
    s.beat(&st, beat(u, "s3", "dev#b", i)).await;
    assert!(row(&st, u).await.unwrap().queue.is_none());
}

#[sqlx::test(migrations = false)]
async fn a_row_is_held_by_its_device_until_another_replaces_it(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    let mut b = beat(u, "s1", "dev#native", i);
    b.file = Some(7);
    s.beat(&st, b).await;
    assert!(s.holds(&[u], "dev#native", 7).await);
    assert!(s.holds(&[u], "dev#tab", 7).await);
    assert!(!s.holds(&[u], "dev#native", 8).await);
    assert!(!s.holds(&[u], "other#native", 7).await);
    assert!(!s.holds(&[u + 1], "dev#native", 7).await);
}

#[sqlx::test(migrations = false)]
async fn a_household_device_is_held_by_the_row_of_the_account_playing_on_it(pool: PgPool) {
    let st = state(&pool).await;
    let (a, b) = (
        user(&pool, "a", true, None).await,
        user(&pool, "b", true, None).await,
    );
    let i = item(&pool).await;
    let mut beat_b = beat(b, "s1", "dev#native", i);
    beat_b.file = Some(7);
    st.account_sessions.beat(&st, beat_b).await;
    assert!(row(&st, a).await.is_none());
    assert!(st.account_sessions.holds(&[a, b], "dev#tab", 7).await);
    assert!(!st.account_sessions.holds(&[a], "dev#tab", 7).await);
}

#[sqlx::test(migrations = false)]
async fn a_device_is_held_by_its_newest_row_only(pool: PgPool) {
    let st = state(&pool).await;
    let (a, b) = (
        user(&pool, "a", true, None).await,
        user(&pool, "b", true, None).await,
    );
    let i = item(&pool).await;
    let mut old = beat(b, "s1", "dev#native", i);
    old.file = Some(7);
    st.account_sessions.beat(&st, old).await;
    let mut new = beat(a, "s2", "dev#native", i);
    new.file = Some(8);
    st.account_sessions.beat(&st, new).await;
    assert!(st.account_sessions.holds(&[a, b], "dev#native", 8).await);
    assert!(!st.account_sessions.holds(&[a, b], "dev#native", 7).await);
}

#[sqlx::test(migrations = false)]
async fn a_reload_of_a_superseded_sid_stays_superseded(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "dev#a", i)).await;
    {
        let mut g = s.0.lock().await;
        g.claimed.get_mut("s1").unwrap().superseded = true;
        g.rows.get_mut(&u).unwrap().row.session_id = "s1".into();
    }
    s.replaced(&st, u, "s1", "s2").await;
    assert!(s.is_superseded("s2").await);
}

#[sqlx::test(migrations = false)]
async fn a_dropped_replacement_clears_its_mark(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    s.beat(&st, beat(u, "s1", "tA", i)).await;
    assert!(s.replacing(u, "s1").await);
    drop(ReplaceGuard::new(&st, "s1"));
    tokio::time::timeout(Duration::from_secs(2), async {
        while s.0.lock().await.claimed["s1"].replacing {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("mark cleared");
    assert!(s.replacing(u, "s1").await);
    let guard = ReplaceGuard::new(&st, "s1");
    assert_eq!(guard.old(), "s1");
    guard.disarm();
    tokio::task::yield_now().await;
    assert!(s.0.lock().await.claimed["s1"].replacing, "disarmed: kept");
}

#[sqlx::test(migrations = false)]
async fn a_file_replaced_while_playing_is_dropped_from_the_row_and_the_row_still_stores(
    pool: PgPool,
) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    let mut b = beat(u, "s1", "tA", i);
    b.file = Some(999_999);
    s.beat(&st, b).await;
    let r = row(&st, u).await.unwrap();
    assert_eq!(r.media_file_id, None, "the missing file is unlinked");
    assert!(
        store::all(&st.db)
            .await
            .unwrap()
            .iter()
            .any(|r| r.user_id == u)
    );
}

#[sqlx::test(migrations = false)]
async fn a_beat_naming_a_gone_file_does_not_link_it_back(pool: PgPool) {
    let st = state(&pool).await;
    let (u, i) = (user(&pool, "a", true, None).await, item(&pool).await);
    let s = &st.account_sessions;
    let mut b = beat(u, "s1", "tA", i);
    b.file = Some(999_999);
    s.beat(&st, b).await;
    let mut again = beat(u, "s1", "tA", i);
    again.file = Some(999_999);
    s.beat(&st, again).await;
    let g = s.0.lock().await;
    let e = &g.rows[&u];
    assert_eq!((e.row.media_file_id, e.gone_file), (None, Some(999_999)));
}

#[sqlx::test(migrations = false)]
async fn an_item_is_open_only_through_an_accessible_library(pool: PgPool) {
    let _ = state(&pool).await;
    let i = item(&pool).await;
    let lib: i32 = sqlx::query_scalar(
        r#"WITH l AS (INSERT INTO libraries (name, "mediaTypes") VALUES ('open', '["movie"]') RETURNING id),
                m AS (UPDATE media SET "libraryId" = (SELECT id FROM l)
                      WHERE id = (SELECT "mediaId" FROM items WHERE id = $1) RETURNING 1)
           SELECT id FROM l"#,
    )
    .bind(i)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        !crate::libraries::acl::items_open(&pool, &[i], &Visibility::in_libs(vec![]))
            .await
            .unwrap()
    );
    assert!(
        crate::libraries::acl::items_open(&pool, &[i], &Visibility::in_libs(vec![lib]))
            .await
            .unwrap()
    );
}
