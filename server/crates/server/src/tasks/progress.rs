//! Progress lives in memory (D19) and is merged into API rows; one coalesced `task.changed` ping per 250 ms.
use crate::{
    engine::{JobProgress, Progress},
    events::{Hub, SseEvent},
    state::AppState,
    sync::MutexExt,
};
use fliks_engine_core::api::{BgJobState, JobDevice, PauseReason};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const DEBOUNCE: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Counter {
    pub current: u64,
    pub total: Option<u64>,
    /// A translation key naming what the task is doing now.
    pub step: Option<String>,
    /// The engine's own state of the job, for an engine task.
    pub engine_state: Option<BgJobState>,
    /// The device of the engine run now.
    pub device: Option<JobDevice>,
    /// Why the engine job is paused, when it is.
    pub pause_reason: Option<PauseReason>,
}

impl Counter {
    /// The percent of an engine job, with the state and device it reports.
    pub fn engine(p: JobProgress) -> Self {
        Self {
            current: p.pct.round().max(0.0) as u64,
            total: Some(100),
            step: None,
            engine_state: Some(p.state),
            device: p.device,
            pause_reason: p.pause_reason,
        }
    }
}

/// The callback that carries an engine job's progress onto a task's counter.
pub fn engine_progress(st: &AppState, task: i64) -> Progress {
    let st = st.clone();
    Arc::new(move |p| {
        st.tasks.progress().set(task, Counter::engine(p));
        st.tasks.progress().ping(&st.hub);
    })
}

#[derive(Default)]
pub struct ProgressHub {
    counters: Mutex<HashMap<i64, Counter>>,
    armed: Arc<AtomicBool>,
}

impl ProgressHub {
    pub fn set(&self, id: i64, counter: Counter) {
        self.counters.lock_clean().insert(id, counter);
    }

    pub fn get(&self, id: i64) -> Option<Counter> {
        self.counters.lock_clean().get(&id).cloned()
    }

    pub fn get_many(&self, ids: &[i64]) -> HashMap<i64, Counter> {
        let map = self.counters.lock_clean();
        ids.iter()
            .filter_map(|id| map.get(id).map(|c| (*id, c.clone())))
            .collect()
    }

    pub fn snapshot(&self) -> HashMap<i64, Counter> {
        self.counters.lock_clean().clone()
    }

    /// A requeued or ended task restarts at 0.
    pub fn clear(&self, id: i64) {
        self.counters.lock_clean().remove(&id);
    }

    /// The first call after a quiet window arms the timer; the ones inside it ride along.
    pub fn ping(&self, hub: &Hub) {
        if self.armed.swap(true, Ordering::SeqCst) {
            return;
        }
        let (hub, armed) = (hub.clone(), self.armed.clone());
        tokio::spawn(async move {
            tokio::time::sleep(DEBOUNCE).await;
            armed.store(false, Ordering::SeqCst);
            hub.emit_admin(SseEvent::TaskChanged {});
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_counter_is_read_back_until_cleared() {
        let hub = ProgressHub::default();
        hub.set(
            7,
            Counter {
                current: 3,
                total: Some(9),
                ..Default::default()
            },
        );
        assert_eq!(hub.get(7).unwrap().current, 3);
        assert_eq!(hub.get_many(&[7, 8]).len(), 1);
        hub.clear(7);
        assert!(hub.get(7).is_none());
    }
}
