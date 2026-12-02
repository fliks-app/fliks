//! The restore gate (D11): closed while a restore holds its claim. A task enters it where it starts;
//! restore waits for the ones that did.
use crate::plugins::Claims;
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;

struct Inner {
    claims: Arc<Claims>,
    running: AtomicUsize,
    idle: Notify,
}

#[derive(Clone)]
pub struct Gate(Arc<Inner>);

/// Counts one running server or engine task until dropped.
pub struct Running(Gate);

impl Gate {
    pub fn new(claims: Arc<Claims>) -> Self {
        Self(Arc::new(Inner {
            claims,
            running: AtomicUsize::new(0),
            idle: Notify::new(),
        }))
    }

    pub fn is_closed(&self) -> bool {
        self.0.claims.is_restoring()
    }

    pub fn running(&self) -> usize {
        self.0.running.load(Ordering::SeqCst)
    }

    /// Counts a task about to start; `None` while a restore holds the gate. Counting comes first, so a restore
    /// that closes the gate afterwards sees the task, and one that closed it before refuses it.
    pub(super) fn enter(&self) -> Option<Running> {
        self.0.running.fetch_add(1, Ordering::SeqCst);
        let running = Running(self.clone());
        (!self.is_closed()).then_some(running)
    }

    pub(super) async fn reopened(&self) {
        self.0.claims.released().await;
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
    use crate::plugins::RESTORE;

    fn gate() -> (Gate, Arc<Claims>) {
        let claims = Arc::new(Claims::default());
        (Gate::new(claims.clone()), claims)
    }

    #[tokio::test]
    async fn idle_waits_for_the_last_guard() {
        let (gate, _) = gate();
        let guard = gate.enter().unwrap();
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
    fn a_restore_claim_closes_the_gate_and_refuses_entry() {
        let (gate, claims) = gate();
        let claim = claims.claim(RESTORE).unwrap();
        assert!(gate.is_closed());
        assert!(gate.enter().is_none());
        assert_eq!(gate.running(), 0);
        drop(claim);
        assert!(!gate.is_closed());
        assert!(gate.enter().is_some());
    }

    #[test]
    fn a_task_counted_before_the_close_is_seen_by_the_restore() {
        let (gate, claims) = gate();
        let running = gate.enter().unwrap();
        let _claim = claims.claim(RESTORE).unwrap();
        assert_eq!(gate.running(), 1);
        drop(running);
        assert_eq!(gate.running(), 0);
    }
}
