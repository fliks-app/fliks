//! The restore gate (D11): while closed the dispatcher starts nothing; restore waits for the running tasks.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;

#[derive(Default)]
struct Inner {
    closed: AtomicBool,
    running: AtomicUsize,
    idle: Notify,
    reopened: Notify,
}

#[derive(Clone, Default)]
pub struct Gate(Arc<Inner>);

/// Counts one running server or engine task until dropped.
pub struct Running(Gate);

impl Gate {
    pub fn close(&self) {
        self.0.closed.store(true, Ordering::SeqCst);
    }

    pub fn open(&self) {
        self.0.closed.store(false, Ordering::SeqCst);
        self.0.reopened.notify_one();
    }

    pub fn is_closed(&self) -> bool {
        self.0.closed.load(Ordering::SeqCst)
    }

    pub fn running(&self) -> usize {
        self.0.running.load(Ordering::SeqCst)
    }

    pub(super) fn enter(&self) -> Running {
        self.0.running.fetch_add(1, Ordering::SeqCst);
        Running(self.clone())
    }

    pub(super) async fn reopened(&self) {
        self.0.reopened.notified().await;
    }

    /// True once no counted task runs, false when `limit` passes first.
    pub async fn wait_idle(&self, limit: Duration) -> bool {
        let wait = async {
            loop {
                let woken = self.0.idle.notified();
                tokio::pin!(woken);
                woken.as_mut().enable();
                if self.running() == 0 {
                    return;
                }
                woken.await;
            }
        };
        tokio::time::timeout(limit, wait).await.is_ok()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        (self.0).0.running.fetch_sub(1, Ordering::SeqCst);
        (self.0).0.idle.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn idle_waits_for_the_last_guard() {
        let gate = Gate::default();
        let guard = gate.enter();
        assert!(!gate.wait_idle(Duration::from_millis(20)).await);
        let waiter = tokio::spawn({
            let gate = gate.clone();
            async move { gate.wait_idle(Duration::from_secs(5)).await }
        });
        tokio::task::yield_now().await;
        drop(guard);
        assert!(waiter.await.unwrap());
    }

    #[test]
    fn close_and_open_flip_the_flag() {
        let gate = Gate::default();
        gate.close();
        assert!(gate.is_closed());
        gate.open();
        assert!(!gate.is_closed());
    }
}
