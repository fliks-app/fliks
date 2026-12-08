//! The global optimizer settings: one JSON document under `app_settings`, written by `PUT /api/optimize/settings`.
use super::Principal;
use crate::settings;
use chrono::{Timelike, Utc};
use fliks_engine_core::api::WorkerDevice;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::collections::BTreeMap;

pub const KEY: &str = "optimize_settings";

/// What happens to the original once its replacement is committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OriginalPolicy {
    Trash,
    Keep,
    Delete,
}

/// Minutes since local midnight; `start > end` wraps over midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Window {
    pub start_min: u16,
    pub end_min: u16,
}

impl Window {
    fn valid(self) -> bool {
        self.start_min < 1440 && self.end_min < 1440 && self.start_min != self.end_min
    }

    pub fn contains(self, minute: u16) -> bool {
        if self.start_min < self.end_min {
            (self.start_min..self.end_min).contains(&minute)
        } else {
            minute >= self.start_min || minute < self.end_min
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Settings {
    /// No new lease outside the window; running jobs finish. `None`: always open.
    pub window: Option<Window>,
    pub optimize_original: OriginalPolicy,
    pub trash_retention_days: u32,
    /// Trash is purged oldest first below this free space.
    pub trash_min_free_gb: u32,
    /// Replaces the `maxJobs` a device declares, by `<scope>/<device>` or a bare device id; 0 takes no encode.
    pub device_max_jobs: BTreeMap<String, u32>,
    /// Hardware playback reads on a device that pause its background GPU jobs; 0 never pauses.
    pub gpu_playback_before_pause: u32,
    /// Per device, keyed like `device_max_jobs`: overrides `gpu_playback_before_pause`.
    pub device_gpu_playback_before_pause: BTreeMap<String, u32>,
    /// CPU weight of a software optimization against the playback budget.
    pub cpu_weight: u32,
    /// No new lease while set; running jobs finish.
    pub paused: bool,
    /// Source health: a file is verified again after this many days; 0 never schedules a verification.
    pub verify_interval_days: u32,
    /// Files queued for verification per hourly pass.
    pub verify_batch: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            window: None,
            optimize_original: OriginalPolicy::Trash,
            trash_retention_days: 7,
            trash_min_free_gb: 20,
            device_max_jobs: BTreeMap::new(),
            gpu_playback_before_pause: 1,
            device_gpu_playback_before_pause: BTreeMap::new(),
            cpu_weight: 2,
            paused: false,
            verify_interval_days: 0,
            verify_batch: 20,
        }
    }
}

impl Settings {
    pub fn check(&self) -> Result<(), &'static str> {
        if self.window.is_some_and(|w| !w.valid()) {
            return Err("window must hold two different minutes below 1440");
        }
        if self.cpu_weight == 0 {
            return Err("cpuWeight must be at least 1");
        }
        if self.verify_batch == 0 {
            return Err("verifyBatch must be at least 1");
        }
        Ok(())
    }

    /// Whether a new lease may start now, in the server's zone.
    pub fn open_at(&self, minute: u16) -> bool {
        self.window.is_none_or(|w| w.contains(minute))
    }

    pub fn open_now(&self) -> bool {
        let t = Utc::now().with_timezone(&crate::jobs::server_tz());
        self.open_at((t.hour() * 60 + t.minute()) as u16)
    }

    /// The slots a device runs: the admin's cap, else what it declares; the CPU's is held under the
    /// engine's ffmpeg budget divided by `cpuWeight` (a cap of 0 stays 0).
    pub fn max_jobs(&self, who: Principal, d: &WorkerDevice) -> u32 {
        let cap = scoped(&self.device_max_jobs, who, &d.id).unwrap_or(d.max_jobs);
        match d.budget {
            Some(budget) if d.id == "cpu" => cap.min((budget / self.cpu_weight.max(1)).max(1)),
            _ => cap,
        }
    }

    /// Hardware reads that pause the device's GPU jobs.
    pub fn gpu_reserve(&self, who: Principal, device: &str) -> u32 {
        scoped(&self.device_gpu_playback_before_pause, who, device)
            .unwrap_or(self.gpu_playback_before_pause)
    }
}

/// The `<scope>/<device>` value, else the bare device id's.
fn scoped(m: &BTreeMap<String, u32>, who: Principal, device: &str) -> Option<u32> {
    m.get(&format!("{}/{device}", who.scope()))
        .or_else(|| m.get(device))
        .copied()
}

/// A missing or unreadable document is the defaults.
pub async fn load(pool: &PgPool) -> sqlx::Result<Settings> {
    let raw = settings::text(pool, KEY).await?;
    Ok(raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

pub async fn save(pool: &PgPool, s: &Settings) -> sqlx::Result<()> {
    let text = serde_json::to_string(s).expect("settings serialise");
    let mut tx = pool.begin().await?;
    settings::set_in(&mut tx, KEY, Some(&text)).await?;
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_wraps_over_midnight() {
        let w = Window {
            start_min: 22 * 60,
            end_min: 6 * 60,
        };
        assert!(w.contains(23 * 60) && w.contains(0) && !w.contains(12 * 60));
        let day = Window {
            start_min: 8 * 60,
            end_min: 18 * 60,
        };
        assert!(day.contains(8 * 60) && !day.contains(18 * 60));
    }

    #[test]
    fn a_device_cap_replaces_the_declared_slots() {
        let mut s = Settings::default();
        s.device_max_jobs.insert("gpu0".into(), 2);
        let l = Principal::Local;
        assert_eq!(
            (
                s.max_jobs(l, &dev("gpu0", 4)),
                s.max_jobs(l, &dev("gpu0", 1))
            ),
            (2, 2)
        );
        assert_eq!(s.max_jobs(l, &dev("cpu", 3)), 3);
    }

    fn dev(id: &str, max_jobs: u32) -> WorkerDevice {
        WorkerDevice {
            id: id.into(),
            name: None,
            encoders: vec![],
            decoders: vec![],
            max_jobs,
            pause: fliks_engine_core::api::PauseMode::Suspend,
            budget: None,
        }
    }

    #[test]
    fn the_cpu_default_follows_the_engine_budget() {
        let s = Settings::default();
        let cpu = |budget| WorkerDevice {
            budget,
            ..dev("cpu", 8)
        };
        let l = Principal::Local;
        assert_eq!(s.max_jobs(l, &cpu(Some(8))), 4);
        assert_eq!(s.max_jobs(l, &cpu(Some(1))), 1);
        assert_eq!(s.max_jobs(l, &cpu(None)), 8);
        let mut capped = Settings::default();
        capped.device_max_jobs.insert("cpu".into(), 6);
        assert_eq!(capped.max_jobs(l, &cpu(Some(8))), 4);
        capped.device_max_jobs.insert("cpu".into(), 0);
        assert_eq!(capped.max_jobs(l, &cpu(Some(8))), 0);
    }

    #[test]
    fn a_gpu_reserve_resolves_scoped_then_bare_then_global() {
        let mut s = Settings::default();
        s.device_gpu_playback_before_pause.insert("gpu0".into(), 3);
        s.device_gpu_playback_before_pause
            .insert("t4/gpu0".into(), 0);
        assert_eq!(s.gpu_reserve(Principal::Token(4), "gpu0"), 0);
        assert_eq!(s.gpu_reserve(Principal::Local, "gpu0"), 3);
        assert_eq!(s.gpu_reserve(Principal::Local, "gpu1"), 1);
    }

    #[test]
    fn a_scoped_cap_wins_over_the_bare_one() {
        let mut s = Settings::default();
        s.device_max_jobs.insert("cpu".into(), 2);
        s.device_max_jobs.insert("local/cpu".into(), 0);
        assert_eq!(s.max_jobs(Principal::Local, &dev("cpu", 3)), 0);
        assert_eq!(s.max_jobs(Principal::Token(4), &dev("cpu", 9)), 2);
        assert!(s.check().is_ok());
    }

    #[test]
    fn an_empty_window_is_refused() {
        let s = Settings {
            window: Some(Window {
                start_min: 60,
                end_min: 60,
            }),
            ..Settings::default()
        };
        assert!(s.check().is_err());
    }
}
