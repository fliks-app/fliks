//! Completion estimate: the speed of the last jobs of each device, stretched over the time window.
use super::settings::{self, Settings};
use super::store::CPU_DEVICE;
use crate::{optimize::select::PerLevelF, state::AppState, tasks::view::OptimizeGate};
use chrono::{DateTime, Timelike, Utc};
use serde::Serialize;
use sqlx::Row;
use std::collections::{BTreeMap, HashMap};

/// Jobs per device and level the speed averages over.
const LAST_JOBS: i64 = 20;
const LEVELS: [&str; 3] = ["metadata", "remux", "reencode"];

/// Playing seconds a level gets through per second of wall time.
#[derive(Default)]
pub struct Speeds {
    /// Summed over the devices, one job each at its slots.
    throughput: HashMap<String, f64>,
}

pub async fn speeds(st: &AppState) -> sqlx::Result<Speeds> {
    let rows = sqlx::query(
        r#"SELECT scope, "deviceId", level, sum(dur)::float8 AS dur, sum(wall)::float8 AS wall FROM (
             SELECT *, row_number() OVER (PARTITION BY scope, "deviceId", level ORDER BY "encodedAt" DESC) AS rn
             FROM (SELECT CASE WHEN result ->> 'cpuFallback' = 'true' THEN $2 ELSE "deviceId" END AS "deviceId",
                          CASE WHEN "workerId" ~ '^t[0-9]+:' THEN split_part("workerId", ':', 1) ELSE 'local' END AS scope,
                          COALESCE(result ->> 'level', payload #>> '{plan,level}') AS level,
                          (payload #>> '{info,durationSeconds}')::float8 AS dur,
                          EXTRACT(EPOCH FROM "encodedAt" - "startedAt")::float8 AS wall, "encodedAt"
                   FROM (SELECT t.payload, t.result, w."deviceId", w."workerId", w."encodedAt", t."startedAt"
                         FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
                         WHERE t.kind = 'optimize' AND t.state = 'running' AND t.phase IN ('staged', 'committing')
                         UNION ALL
                         SELECT payload, result, "deviceId", "workerId", "encodedAt", "startedAt" FROM optimize_encodes
                         WHERE kind = 'optimize' AND outcome = 'done') j
                   WHERE "encodedAt" IS NOT NULL AND "startedAt" IS NOT NULL
                     AND "deviceId" IS NOT NULL AND payload #>> '{info,durationSeconds}' IS NOT NULL) d) t
           WHERE rn <= $1 AND wall > 0 GROUP BY scope, "deviceId", level"#,
    )
    .bind(LAST_JOBS)
    .bind(CPU_DEVICE)
    .fetch_all(&st.db)
    .await?;
    let workers = st.queue.workers();
    let mut out = Speeds::default();
    // No live worker, no throughput: history at one slot would promise an end nobody works towards.
    if workers.is_empty() || rows.is_empty() {
        return Ok(out);
    }
    let conf = settings::load(&st.db).await?;
    for r in rows {
        let (scope, device, level): (String, String, Option<String>) =
            (r.get("scope"), r.get("deviceId"), r.get("level"));
        let (dur, wall): (f64, f64) = (r.get("dur"), r.get("wall"));
        let Some(level) = level else { continue };
        // Each scope's own cap for the device; a device no live worker of that scope offers does not count.
        let Some(slots) = workers
            .iter()
            .filter(|(_, w, _)| w.principal.scope() == scope)
            .flat_map(|(_, w, _)| w.devices.iter().map(|d| (w.principal, d)))
            .filter(|(_, d)| d.id == device)
            .map(|(who, d)| conf.max_jobs(who, &d.id, d.max_jobs))
            .max()
        else {
            continue;
        };
        *out.throughput.entry(level).or_default() += dur / wall * f64::from(slots);
    }
    Ok(out)
}

impl Speeds {
    fn seconds(&self, level: &str, play: f64) -> Option<f64> {
        self.throughput
            .get(level)
            .filter(|t| **t > 0.0)
            .map(|t| play / t)
    }

    /// Estimated encoding seconds per level for these playing seconds; none without history.
    pub fn estimate(&self, play: &PerLevelF) -> PerLevelOpt {
        PerLevelOpt {
            metadata: self.seconds("metadata", play.metadata),
            remux: self.seconds("remux", play.remux),
            reencode: self.seconds("reencode", play.reencode),
        }
    }
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct PerLevelOpt {
    pub metadata: Option<f64>,
    pub remux: Option<f64>,
    pub reencode: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LevelLeft {
    pub jobs: i64,
    pub play_seconds: f64,
    pub estimate_seconds: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    pub per_level: BTreeMap<String, LevelLeft>,
    /// Wall seconds until the queue is empty, the closed hours of the window included; none when a level
    /// with jobs has no history yet.
    pub eta_seconds: Option<f64>,
    #[serde(with = "crate::http::json::iso_ms::opt")]
    pub ends_at: Option<DateTime<Utc>>,
    /// Why no ETA is given: the work waits for the queue, the global pause or a worker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suspended: Option<&'static str>,
}

/// What is queued or running, and when it should end.
pub async fn remaining(st: &AppState, gate: &OptimizeGate) -> sqlx::Result<Estimate> {
    let rows = sqlx::query(
        r#"SELECT t.payload #>> '{plan,level}' AS level, count(*) AS n,
             COALESCE(sum(COALESCE((t.payload #>> '{info,durationSeconds}')::float8, 0) * (1 - w.progress)), 0)::float8 AS play
           FROM tasks t JOIN worker_jobs w ON w."taskId" = t.id
           WHERE t.kind = 'optimize' AND (t.state = 'queued' OR (t.state = 'running' AND t.phase = 'leased'))
           GROUP BY 1"#,
    )
    .fetch_all(&st.db)
    .await?;
    let sp = speeds(st).await?;
    let conf = settings::load(&st.db).await?;
    let mut per_level = BTreeMap::new();
    let (mut work, mut known) = (0.0, true);
    for r in rows {
        let Some(level) = r.get::<Option<String>, _>("level") else {
            continue;
        };
        let play: f64 = r.get("play");
        let secs = sp.seconds(&level, play);
        match secs {
            Some(s) => work += s,
            None => known = false,
        }
        per_level.insert(
            level,
            LevelLeft {
                jobs: r.get("n"),
                play_seconds: play,
                estimate_seconds: secs,
            },
        );
    }
    debug_assert!(per_level.keys().all(|k| LEVELS.contains(&k.as_str())));
    let suspended = if per_level.is_empty() {
        None
    } else if gate.paused {
        Some("paused")
    } else if gate.global_pause {
        Some("global_pause")
    } else if gate.no_worker {
        Some("no_worker")
    } else {
        None
    };
    let eta = (known && suspended.is_none()).then(|| conf.stretch(work));
    Ok(Estimate {
        suspended,
        per_level,
        eta_seconds: eta,
        ends_at: eta.map(|s| Utc::now() + chrono::Duration::milliseconds((s * 1000.0) as i64)),
    })
}

/// Wall seconds `work` seconds of encoding take from `minute` of the day, closed hours skipped.
pub fn stretch_from(window: Option<settings::Window>, minute: u16, work: f64) -> f64 {
    let Some(w) = window else { return work };
    let (mut left, mut wall, mut m) = (work, 0.0, u32::from(minute));
    // Beyond 60 days the answer is not an estimate any more.
    for _ in 0..60 * 24 * 60 {
        if left <= 0.0 {
            break;
        }
        if w.contains((m % 1440) as u16) {
            let take = left.min(60.0);
            left -= take;
            wall += take;
        } else {
            wall += 60.0;
        }
        m += 1;
    }
    wall
}

impl Settings {
    pub fn stretch(&self, work: f64) -> f64 {
        let t = Utc::now().with_timezone(&crate::jobs::server_tz());
        stretch_from(self.window, (t.hour() * 60 + t.minute()) as u16, work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::settings::Window;

    #[test]
    fn closed_hours_lengthen_the_estimate() {
        let w = Some(Window {
            start_min: 60,
            end_min: 120,
        });
        assert_eq!(stretch_from(None, 0, 600.0), 600.0);
        // 10 min of work at 00:00 waits for 01:00: 60 min closed, then 10 open.
        assert_eq!(stretch_from(w, 0, 600.0), 4200.0);
        assert_eq!(stretch_from(w, 70, 600.0), 600.0);
    }

    async fn encode(pool: &sqlx::PgPool, worker: &str) {
        sqlx::query(
            r#"INSERT INTO optimize_encodes ("jobId", kind, outcome, payload, "profileHash", "deviceId", "workerId",
                 "startedAt", "encodedAt")
               VALUES (nextval('"worker_jobs_jobId_seq"'), 'optimize', 'done',
                 '{"plan": {"level": "reencode"}, "info": {"durationSeconds": 100}}', 'h', 'gpu0', $1,
                 now() - interval '10 seconds', now())"#,
        )
        .bind(worker)
        .execute(pool)
        .await
        .unwrap();
    }

    fn worker(principal: crate::queue::Principal, slots: u32) -> crate::queue::Worker {
        let device = serde_json::from_value(serde_json::json!(
            {"id": "gpu0", "encoders": [], "decoders": [], "maxJobs": slots, "pause": "suspend"}
        ))
        .unwrap();
        crate::queue::Worker {
            principal,
            engine_version: "1".into(),
            devices: vec![device],
            features: vec![],
        }
    }

    #[sqlx::test(migrations = false)]
    async fn two_workers_with_the_same_device_id_add_their_own_throughput(pool: sqlx::PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        let st = AppState::new(
            pool.clone(),
            crate::config::Config::from_lookup(|_| None),
            "0123456789abcdef0123456789abcdef",
        );
        encode(&pool, "inst").await;
        encode(&pool, "t1:inst").await;
        let none = speeds(&st).await.unwrap();
        let play = PerLevelF {
            metadata: 0.0,
            remux: 0.0,
            reencode: 300.0,
        };
        assert!(
            none.estimate(&play).reencode.is_none(),
            "no worker, no throughput"
        );
        st.queue
            .register("inst".into(), worker(crate::queue::Principal::Local, 1));
        st.queue.register(
            "t1:inst".into(),
            worker(crate::queue::Principal::Token(1), 2),
        );
        // 10 play seconds per wall second per slot: 1 slot + 2 slots.
        let secs = speeds(&st).await.unwrap().estimate(&play).reencode.unwrap();
        assert!((secs - 10.0).abs() < 0.01, "{secs}");
    }

    #[sqlx::test(migrations = false)]
    async fn an_empty_queue_is_not_suspended_without_a_worker(pool: sqlx::PgPool) {
        crate::db::migrate(&pool).await.unwrap();
        let st = AppState::new(
            pool.clone(),
            crate::config::Config::from_lookup(|_| None),
            "0123456789abcdef0123456789abcdef",
        );
        let gate = OptimizeGate {
            no_worker: true,
            ..Default::default()
        };
        let e = remaining(&st, &gate).await.unwrap();
        assert_eq!(e.suspended, None);
        assert_eq!(e.eta_seconds, Some(0.0));
    }
}
