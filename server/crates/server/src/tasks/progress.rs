//! Progress lives in memory (D19) and is merged into API rows; one coalesced `task.changed` ping per 250 ms.
use crate::{
    events::{Hub, SseEvent},
    sync::MutexExt,
};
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
                step: None,
            },
        );
        assert_eq!(hub.get(7).unwrap().current, 3);
        assert_eq!(hub.get_many(&[7, 8]).len(), 1);
        hub.clear(7);
        assert!(hub.get(7).is_none());
    }
}
