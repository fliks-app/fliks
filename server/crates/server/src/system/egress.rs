//! Media egress for the dashboard (`docs/spec/system.md` section J): a one-minute sampler over the engine's
//! byte counters, its 24 h in-memory ring and `GET /api/system/egress`.
use crate::{
    engine::SessionFilter,
    http::{
        AppError,
        auth::{ApiAuthed, Caller},
    },
    presence::{is_remote, now_ms},
    settings,
    state::AppState,
    sync::MutexExt,
};
use axum::{
    Json,
    extract::{Query, State},
};
use fliks_domain::acl::{Action, Subject};
use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};

const INTERVAL: Duration = Duration::from_secs(60);
/// 24 h of minutes.
const CAPACITY: usize = 1440;
const UPLOAD_KEY: &str = "wan_upload_mbps";

/// The bytes sent during the minute ending at `t` (epoch ms): all of them, and those to remote clients.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub t: f64,
    pub total_bytes: f64,
    pub wan_bytes: f64,
}

/// What one sample reads from the engine: its counter and the cumulative bytes of each remote session.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub instance_id: String,
    pub total: f64,
    pub remote: Vec<(String, f64)>,
}

/// Turns cumulative engine counters into per-minute points (`system.md` rules 54-55).
pub struct Sampler {
    instance: Option<String>,
    total: f64,
    /// Per remote session: its last cumulative bytes and when it was last listed (epoch ms).
    sids: HashMap<String, (f64, f64)>,
    /// Epoch ms the ring started collecting.
    since: f64,
    points: VecDeque<Point>,
}

impl Default for Sampler {
    fn default() -> Self {
        Self {
            instance: None,
            total: 0.0,
            sids: HashMap::new(),
            since: now_ms(),
            points: VecDeque::new(),
        }
    }
}

/// A session the engine stops listing (a tombstone, a relocation) keeps its baseline this long.
const BASELINE_TTL_MS: f64 = 600_000.0;

/// Bytes since the last read; a counter that went backwards restarted, so its value is the delta.
fn delta(last: f64, now: f64) -> f64 {
    if now >= last { now - last } else { now }
}

impl Sampler {
    /// The first reading of a host run only sets the baselines; a new engine instance starts from zero.
    /// A point never holds more outside bytes than total bytes.
    pub fn record(&mut self, at: f64, r: Reading) {
        let renewed = self.instance.as_deref().is_some_and(|i| i != r.instance_id);
        if renewed {
            self.total = 0.0;
            self.sids.clear();
        }
        if self.instance.is_some() {
            let total = delta(self.total, r.total);
            let wan: f64 = r
                .remote
                .iter()
                .map(|(sid, b)| delta(self.sids.get(sid).map_or(0.0, |s| s.0), *b))
                // Not `sum()`: an empty f64 sum is -0.0, shown as "-0 Mbps".
                .fold(0.0, |acc, b| acc + b);
            if self.points.len() == CAPACITY {
                self.points.pop_front();
            }
            self.points.push_back(Point {
                t: at,
                total_bytes: total,
                wan_bytes: wan.min(total),
            });
        }
        self.instance = Some(r.instance_id);
        self.total = r.total;
        self.sids
            .retain(|_, (_, seen)| at - *seen < BASELINE_TTL_MS);
        self.sids
            .extend(r.remote.into_iter().map(|(sid, b)| (sid, (b, at))));
    }

    /// The points since `from`, oldest first.
    pub(crate) fn points_since(&self, from: f64) -> Vec<Point> {
        self.points
            .iter()
            .filter(|p| p.t >= from)
            .copied()
            .collect()
    }
}

/// The engine's counters now: `None` when the front does not answer or its counter is absent (an engine
/// that predates it), which is unknown, not a reset.
pub(crate) async fn read(st: &AppState) -> Option<Reading> {
    let node = st.engine.load().await?;
    let total = node.egress_bytes?;
    let all = SessionFilter::default();
    let (sessions, live) = tokio::join!(st.engine.list_sessions(&all), st.engine.list_live(None));
    let mut remote: Vec<(String, f64)> = sessions
        .ok()?
        .into_iter()
        .filter(|s| is_remote(&s.tags))
        .map(|s| (s.session_id, s.bytes_served))
        .collect();
    remote.extend(
        live.ok()?
            .into_iter()
            .filter(|s| is_remote(&s.tags))
            .map(|s| (s.session_id, s.bytes_served)),
    );
    Some(Reading {
        instance_id: node.instance_id,
        total,
        remote,
    })
}

/// One sample, appended to the ring; skipped while the engine does not answer.
pub async fn sample(st: &AppState) {
    if let Some(r) = read(st).await {
        st.system.egress.lock_clean().record(now_ms(), r);
    }
}

pub fn spawn(st: &AppState) {
    if crate::jobs::cron_disabled() {
        return;
    }
    let st = st.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(INTERVAL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            sample(&st).await;
        }
    });
}

/// `wan_upload_mbps`: a positive number; empty clears it.
pub fn validate_setting(key: &str, value: &str) -> Result<(), String> {
    if key != UPLOAD_KEY || value.trim().is_empty() {
        return Ok(());
    }
    match value.trim().parse::<f64>() {
        Ok(n) if n.is_finite() && n > 0.0 => Ok(()),
        _ => Err(format!("{UPLOAD_KEY} must be a positive number")),
    }
}

/// The stored upload speed in Mbit/s; unset or not a positive number is `None`.
async fn upload_mbps(st: &AppState) -> Option<f64> {
    let raw = settings::text(&st.db, UPLOAD_KEY).await.ok().flatten()?;
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n > 0.0)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Egress {
    interval_seconds: u64,
    since: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    upload_mbps: Option<f64>,
    points: Vec<Point>,
}

#[utoipa::path(get, path = "/api/system/egress", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn egress(
    State(st): State<AppState>,
    a: ApiAuthed,
    Query(q): Query<Vec<(String, String)>>,
) -> Result<Json<Egress>, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    let hours = q
        .iter()
        .find(|(k, _)| k == "hours")
        .and_then(|(_, v)| v.parse::<i64>().ok())
        .unwrap_or(24)
        .clamp(1, 24);
    let (since, points) = {
        let s = st.system.egress.lock_clean();
        (
            s.since,
            s.points_since(now_ms() - hours as f64 * 3_600_000.0),
        )
    };
    Ok(Json(Egress {
        interval_seconds: INTERVAL.as_secs(),
        since,
        upload_mbps: upload_mbps(&st).await,
        points,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(instance: &str, total: f64, remote: &[(&str, f64)]) -> Reading {
        Reading {
            instance_id: instance.into(),
            total,
            remote: remote.iter().map(|(s, b)| ((*s).into(), *b)).collect(),
        }
    }

    fn points(s: &Sampler) -> Vec<(f64, f64)> {
        s.points
            .iter()
            .map(|p| (p.total_bytes, p.wan_bytes))
            .collect()
    }

    #[test]
    fn the_first_reading_sets_baselines_and_the_next_gives_deltas() {
        let mut s = Sampler::default();
        s.record(1.0, reading("a", 1000.0, &[("r", 100.0)]));
        assert!(points(&s).is_empty());
        s.record(2.0, reading("a", 1500.0, &[("r", 160.0), ("new", 40.0)]));
        assert_eq!(
            points(&s),
            [(500.0, 100.0)],
            "a new session starts from zero"
        );
        s.record(3.0, reading("a", 1500.0, &[("new", 40.0)]));
        assert_eq!(
            points(&s)[1],
            (0.0, 0.0),
            "a session that left adds nothing"
        );
    }

    #[test]
    fn no_remote_session_is_a_positive_zero() {
        let mut s = Sampler::default();
        s.record(1.0, reading("a", 1000.0, &[]));
        s.record(2.0, reading("a", 1500.0, &[]));
        assert!(s.points[0].wan_bytes.is_sign_positive());
    }

    #[test]
    fn a_counter_going_backwards_is_a_reset_and_gives_its_value() {
        let mut s = Sampler::default();
        s.record(1.0, reading("a", 1000.0, &[("r", 100.0)]));
        s.record(2.0, reading("a", 30.0, &[("r", 20.0)]));
        assert_eq!(points(&s), [(30.0, 20.0)]);
    }

    #[test]
    fn a_new_instance_drops_every_baseline() {
        let mut s = Sampler::default();
        s.record(1.0, reading("a", 1000.0, &[("r", 100.0)]));
        s.record(2.0, reading("b", 5000.0, &[("r", 900.0)]));
        assert_eq!(
            points(&s),
            [(5000.0, 900.0)],
            "a counter that restarted at zero is all new, even when it is above the old one"
        );
    }

    #[test]
    fn a_session_missing_from_one_reading_keeps_its_baseline() {
        let mut s = Sampler::default();
        s.record(0.0, reading("a", 10_000.0, &[("r", 3000.0)]));
        s.record(60_000.0, reading("a", 10_500.0, &[]));
        s.record(120_000.0, reading("a", 11_000.0, &[("r", 3200.0)]));
        assert_eq!(
            points(&s),
            [(500.0, 0.0), (500.0, 200.0)],
            "only the bytes sent since its last reading, not its whole counter"
        );
    }

    #[test]
    fn a_baseline_unseen_for_ten_minutes_is_dropped() {
        let mut s = Sampler::default();
        s.record(0.0, reading("a", 1000.0, &[("r", 900.0)]));
        s.record(600_000.0, reading("a", 1500.0, &[]));
        s.record(660_000.0, reading("a", 2000.0, &[("r", 950.0)]));
        assert_eq!(
            points(&s)[1],
            (500.0, 500.0),
            "a new session, clamped to the total"
        );
    }

    #[test]
    fn outside_bytes_never_exceed_the_total() {
        let mut s = Sampler::default();
        s.record(0.0, reading("a", 100.0, &[]));
        s.record(60_000.0, reading("a", 150.0, &[("r", 400.0)]));
        assert_eq!(points(&s), [(50.0, 50.0)]);
    }

    #[test]
    fn a_skipped_sample_leaves_one_point_for_the_whole_gap() {
        let mut s = Sampler::default();
        s.record(0.0, reading("a", 1000.0, &[("r", 100.0)]));
        s.record(180_000.0, reading("a", 1900.0, &[("r", 700.0)]));
        assert_eq!(s.points.len(), 1);
        assert_eq!(
            s.points.back().map(|p| (p.t, p.total_bytes, p.wan_bytes)),
            Some((180_000.0, 900.0, 600.0))
        );
    }

    #[test]
    fn the_ring_keeps_a_day() {
        let mut s = Sampler::default();
        for i in 0..=(CAPACITY + 5) {
            s.record(i as f64, reading("a", i as f64, &[]));
        }
        assert_eq!(s.points.len(), CAPACITY);
        assert_eq!(s.points.back().map(|p| p.t), Some((CAPACITY + 5) as f64));
    }

    #[test]
    fn the_upload_setting_is_a_positive_number() {
        let ok = |v| validate_setting("wan_upload_mbps", v).is_ok();
        assert!(ok("40") && ok("0.5") && ok("") && ok(" 10 "));
        assert!(!ok("0") && !ok("-3") && !ok("abc") && !ok("NaN") && !ok("inf"));
        assert!(validate_setting("other", "abc").is_ok());
    }
}
