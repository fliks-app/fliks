use super::{Kind, Qoe, SessionRef, playbacks, routes, store};
use crate::events::event::PlayState;
use fliks_domain::qoe::{Confidence, Verdict, parse_events, parse_sample};
use serde_json::{Value, json};
use sqlx::PgPool;

fn sref(sid: &str, user: Option<i32>) -> SessionRef {
    SessionRef {
        session_id: sid.into(),
        user_id: user,
        media_file_id: None,
        media_title: Some("t".into()),
        started_at: super::now_ms(),
        last_beat: super::now_ms(),
        device_label: Some("dev".into()),
        system_name: None,
        app_version: None,
        kind: Kind::Directplay,
        quality: None,
        transcode_reasons: json!([]),
        state: PlayState::Playing,
        attributed_user_id: None,
    }
}

async fn qoe(pool: &PgPool) -> Qoe {
    crate::db::migrate(pool).await.unwrap();
    let q = Qoe::new(pool.clone());
    q.reload_enabled().await;
    q
}

fn sample(playback: &str, stalls: u32) -> Value {
    json!({"engine": "shaka", "stallCount": stalls, "stallMs": stalls * 500, "playbackId": playback,
           "droppedFrames": 0, "decodedFrames": 1000, "bufferAheadS": 20, "bandwidthBps": 9e6})
}

async fn rows(pool: &PgPool) -> Vec<store::QoeRow> {
    sqlx::query_as!(
        store::QoeRow,
        r#"SELECT * FROM playback_qoe_sessions ORDER BY "sessionId""#
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn nothing_is_stored_before_a_sample_or_event_and_a_flush_upserts(pool: PgPool) {
    let q = qoe(&pool).await;
    let s = sref("a", Some(1));
    q.register(&s);
    q.flush("a").await;
    assert!(rows(&pool).await.is_empty());
    q.record_sample(&s, &parse_sample(&sample("p", 0)).unwrap());
    q.flush("a").await;
    q.flush("a").await;
    let r = rows(&pool).await;
    assert_eq!(
        (r.len(), r[0].playbackId.as_deref(), r[0].engine.as_deref()),
        (1, Some("p"), Some("shaka"))
    );
    assert_eq!(r[0].playMethod.as_deref(), Some("directplay"));
}

#[sqlx::test(migrations = false)]
async fn events_are_stored_with_their_cause_and_capped_at_200(pool: PgPool) {
    let q = qoe(&pool).await;
    let s = sref("a", Some(1));
    let now = super::now_ms();
    let evs = json!(
        (0..60)
            .map(|i| json!({"type": "stall", "at": now - f64::from(i), "durationMs": 100}))
            .collect::<Vec<_>>()
    );
    for _ in 0..5 {
        q.record_events(&s, &parse_events(&evs, now, None), Some("p".into()));
    }
    q.flush("a").await;
    let n = sqlx::query_scalar!(r#"SELECT count(*) AS "n!" FROM playback_qoe_events"#)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 200);
    let data = sqlx::query_scalar!("SELECT data FROM playback_qoe_events LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(data["cause"], "unknown");
    assert!(data.get("serverLoad").is_some());
    assert_eq!(rows(&pool).await[0].stallCount, 250);
}

#[sqlx::test(migrations = false)]
async fn a_stall_over_a_dropped_segment_wait_is_the_servers(pool: PgPool) {
    let q = qoe(&pool).await;
    let s = sref("a", Some(1));
    q.register(&s);
    q.observe_abandoned("a", 3.0, 15_000.0);
    let now = super::now_ms();
    let evs = json!([{"type": "stall", "at": now, "durationMs": 15_000, "bufferAheadS": 0.2,
                      "bandwidthBps": 3e6, "variantBitrate": 5e6}]);
    q.record_events(&s, &parse_events(&evs, now, None), Some("p".into()));
    q.flush("a").await;
    let data = sqlx::query_scalar!("SELECT data FROM playback_qoe_events LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(data["cause"], "server");
    assert_eq!(data["causeReason"], "qoe.stall.server_wait");
}

#[sqlx::test(migrations = false)]
async fn sessions_of_one_playback_share_a_restated_verdict(pool: PgPool) {
    let q = qoe(&pool).await;
    let (a, b) = (sref("a", Some(1)), sref("b", Some(1)));
    q.record_sample(&a, &parse_sample(&sample("p", 0)).unwrap());
    q.flush("a").await;
    let now = super::now_ms();
    let stall = json!([{"type": "stall", "at": now, "durationMs": 30000, "bufferAheadS": 0}]);
    q.record_sample(&b, &parse_sample(&sample("p", 1)).unwrap());
    q.record_events(&b, &parse_events(&stall, now, None), None);
    q.flush("b").await;
    let r = rows(&pool).await;
    assert_eq!(r[0].playbackVerdict, r[1].playbackVerdict);
    assert_ne!(r[0].playbackVerdict, "ok");
    let page = store::page(
        &pool,
        &store::PageFilter {
            floor: super::at(now - 2e9),
            since: super::at(now - 1e9),
            verdict: None,
            user_id: Some(1),
            devices: &["dev".to_owned()],
            limit: 50,
            offset: 0,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (page.len(), page[0].total, page[0].key.as_str()),
        (1, 1, "1:p")
    );
    let merged = playbacks::merge_playbacks(r);
    assert_eq!(merged[0].session_ids, ["a", "b"]);
    let sum = playbacks::summary(
        &store::summary_rows(&pool, super::at(now - 2e9), super::at(now - 1e9))
            .await
            .unwrap(),
    );
    assert_eq!(sum["byDevice"][0]["sessions"], 1);
    assert_eq!(sum["byDevice"][0]["stallSessions"], 1);
    assert_eq!(sum["byDevice"][0]["raw"], json!(["dev"]));
}

#[sqlx::test(migrations = false)]
async fn a_copy_that_fell_back_after_a_slow_start_is_a_device_problem(pool: PgPool) {
    let q = qoe(&pool).await;
    let now = super::now_ms();
    let mut a = sref("a", Some(1));
    a.started_at = now - 40_000.0;
    let fallback = json!([{"type": "reload", "at": now - 9_500.0, "reason": "remux_fallback"}]);
    q.record_events(&a, &parse_events(&fallback, now, None), Some("p".into()));
    q.flush("a").await;
    let mut b = sref("b", Some(1));
    (b.kind, b.transcode_reasons) = (
        Kind::Transcode,
        json!([{"flag": "ClientRejectedCopy", "message": "m"}]),
    );
    q.record_sample(&b, &parse_sample(&sample("p", 0)).unwrap());
    let start = json!([{"type": "start", "at": now, "durationMs": 35_000}]);
    q.record_events(&b, &parse_events(&start, now, None), None);
    q.flush("b").await;
    let r = rows(&pool).await;
    assert_eq!((r[0].fallbackReloads, r[1].startupMs), (1, Some(35_000)));
    assert_eq!(r[0].playbackVerdict, "device");
    let p = &playbacks::merge_playbacks(r)[0];
    assert_eq!(
        (p.diag.verdict, p.diag.confidence),
        (Verdict::Device, Confidence::High)
    );
    assert_eq!(
        p.diag.reasons,
        ["qoe.reason.copy_fallback", "qoe.reason.slow_start"]
    );
}

#[sqlx::test(migrations = false)]
async fn a_disabled_setting_records_nothing_and_purge_keeps_recent_rows(pool: PgPool) {
    let q = qoe(&pool).await;
    sqlx::query!(r#"INSERT INTO app_settings ("key", "value") VALUES ('qoe_enabled', 'false')"#)
        .execute(&pool)
        .await
        .unwrap();
    q.settings_changed(&["qoe_enabled".into()]).await;
    assert!(!q.enabled());
    q.record_sample(&sref("a", None), &parse_sample(&sample("p", 0)).unwrap());
    assert!(q.tracked_session("a").is_none());
    sqlx::query!(r#"UPDATE app_settings SET "value" = NULL"#)
        .execute(&pool)
        .await
        .unwrap();
    q.settings_changed(&["qoe_enabled".into()]).await;
    q.record_sample(&sref("a", None), &parse_sample(&sample("p", 0)).unwrap());
    q.flush("a").await;
    q.purge_old().await;
    assert_eq!(rows(&pool).await.len(), 1);
    sqlx::query!(r#"UPDATE playback_qoe_sessions SET "lastSeenAt" = now() - interval '31 days'"#)
        .execute(&pool)
        .await
        .unwrap();
    q.purge_old().await;
    assert!(rows(&pool).await.is_empty());
}

#[sqlx::test(migrations = false)]
async fn session_end_stamps_the_row_once_and_a_sample_revives_it(pool: PgPool) {
    let q = qoe(&pool).await;
    let s = sref("a", None);
    q.record_sample(&s, &parse_sample(&sample("p", 0)).unwrap());
    q.session_ended("a");
    q.flush("a").await;
    assert!(rows(&pool).await[0].endedAt.is_some());
    q.record_sample(&s, &parse_sample(&sample("p", 0)).unwrap());
    q.flush("a").await;
    assert!(rows(&pool).await[0].endedAt.is_none());
}

#[test]
fn query_numbers_follow_js_number() {
    let n = |s| routes::int(Some(s));
    assert_eq!(
        (n("5"), n(" 7 "), n("1e3"), n("-2.9"), n("0x10")),
        (Some(5), Some(7), Some(1000), Some(-2), Some(16))
    );
    assert_eq!((n("abc"), n("Infinity"), n("1,5")), (None, None, None));
    assert_eq!(
        (n("0X1f"), n("0B11"), n("0x+1"), n("0x")),
        (Some(31), Some(3), None, None)
    );
    assert_eq!((routes::int(Some("")), routes::int(None)), (None, None));
}

#[test]
fn devices_are_repeated_values_and_a_lone_empty_one_is_no_filter() {
    let q = |v: &[&str]| -> Vec<(String, String)> {
        v.iter().map(|d| ("device".into(), (*d).into())).collect()
    };
    assert!(routes::devices(&q(&[""])).is_empty());
    assert_eq!(routes::devices(&q(&["", "a,b"])), ["", "a,b"]);
    assert_eq!(
        routes::devices(&q(&[&"é".repeat(512), &"😀".repeat(257)])).len(),
        1
    );
}

fn srow(device: &str, stalls: i64, verdict: &str) -> store::SummaryRow {
    store::SummaryRow {
        device: Some(device.into()),
        system_name: None,
        engine: None,
        hw: None,
        verdict: Some(verdict.into()),
        stalls: Some(stalls),
        dropped: None,
        decoded: None,
    }
}

#[test]
fn a_device_struggles_from_five_playbacks_with_half_of_them_stalling() {
    let mut rows: Vec<_> = (0..3).map(|_| srow("TV", 2, "device")).collect();
    rows.push(srow("TV", 1, "network"));
    rows.extend((0..2).map(|_| srow("TV", 0, "ok")));
    rows.extend((0..4).map(|_| srow("Phone", 3, "network")));
    rows.extend(
        (0..5)
            .map(|_| srow("Laptop", 1, "ok"))
            .chain((0..5).map(|_| srow("Laptop", 0, "ok"))),
    );
    rows.extend((0..5).map(|_| srow("Tablet", 0, "ok")));
    let got: Vec<_> = playbacks::struggling(&rows)
        .into_iter()
        .map(|s| (s.device, s.stall_pct, s.verdict))
        .collect();
    assert_eq!(
        got,
        [
            ("Laptop".to_owned(), 50, "ok".to_owned()),
            ("TV".to_owned(), 66, "device".to_owned())
        ]
    );
}

fn ua_row(device: &str, stalls: i64) -> store::SummaryRow {
    store::SummaryRow {
        system_name: Some("Linux".into()),
        ..srow(device, stalls, "network")
    }
}

#[test]
fn a_user_agent_is_keyed_without_its_versions() {
    let key = playbacks::device_key;
    let chrome = |v: &str| {
        format!("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/{v} Safari/537.36")
    };
    assert_eq!(key(&chrome("130.0.0.0")), key(&chrome("131.0.6778.85")));
    assert_ne!(
        key(&chrome("130.0.0.0")),
        key("Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0")
    );
    assert_ne!(
        key("Mozilla/5.0 (Linux; Android 14; Pixel 8)"),
        key("Mozilla/5.0 (Linux; Android 14; Pixel 7)")
    );
    assert_ne!(
        key("Mozilla/5.0 (Linux; Android 14; Pixel 8)"),
        key("Mozilla/5.0 (Linux; Android 13; Pixel 8)")
    );
    assert_eq!(
        key("App Electron/33.2.0 CFNetwork/1568 OS 18_0"),
        key("App Electron/34.0.1 CFNetwork/1600 OS 18_1")
    );
    assert_eq!(key("TV"), "TV");
}

#[test]
fn a_device_whose_user_agent_changes_per_version_still_struggles() {
    let ua = |v: u32| format!("Mozilla/5.0 Chrome/13{v}.0.0.0 Safari/537.36");
    let rows: Vec<_> = (0..3)
        .flat_map(|v| [ua_row(&ua(v), 1), ua_row(&ua(v), 1)])
        .collect();
    let got = playbacks::struggling(&rows);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].key, playbacks::device_key(&ua(0)));
    assert_eq!(
        (got[0].device.as_str(), got[0].system_name.as_deref()),
        (ua(0).as_str(), Some("Linux"))
    );
    let next: Vec<_> = (1..4)
        .flat_map(|v| [ua_row(&ua(v), 1), ua_row(&ua(v), 1)])
        .collect();
    assert_eq!(playbacks::struggling(&next)[0].key, got[0].key);
}

#[test]
fn the_summary_merges_the_versions_of_a_device_and_lists_its_raw_labels() {
    let rows = [
        ua_row("Mozilla/5.0 Chrome/131.0.0.0", 1),
        ua_row("Mozilla/5.0 Chrome/130.0.0.0", 0),
        ua_row("Mozilla/5.0 Chrome/131.0.0.0", 0),
    ];
    let sum = playbacks::summary(&rows);
    let by = sum["byDevice"].as_array().unwrap();
    assert_eq!(by.len(), 1);
    assert_eq!(
        (&by[0]["sessions"], &by[0]["stallSessions"]),
        (&json!(3), &json!(1))
    );
    assert_eq!(by[0]["device"], "Mozilla/5.0 Chrome/131.0.0.0");
    assert_eq!(
        by[0]["raw"],
        json!([
            "Mozilla/5.0 Chrome/131.0.0.0",
            "Mozilla/5.0 Chrome/130.0.0.0"
        ])
    );
}
