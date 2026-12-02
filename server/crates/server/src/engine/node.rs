//! The one reader of the front's own `GET /v1/node` and its cached `GET /v1/nodes` (the dashboard's load,
//! versions, node counts and egress counter).
use super::{Engine, calls::NODES_TIMEOUT};
use fliks_engine_core::api::{NodeLoad, NodeStatus};
use std::{
    future::Future,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

/// How long one read answers every caller: the KPI, the egress sampler and the metrics scrape.
const FRESH: Duration = Duration::from_secs(5);

/// The last read of one route, failed ones included, so a down engine is not polled by every caller.
struct Slot<T>(Mutex<Option<(Instant, Option<T>)>>);

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T: Clone> Slot<T> {
    /// The cached read, or `read` when it is older than [`FRESH`]; callers wait for the one read in flight.
    async fn get(&self, read: impl Future<Output = Option<T>>) -> Option<T> {
        let mut last = self.0.lock().await;
        if let Some((at, v)) = last.as_ref()
            && at.elapsed() < FRESH
        {
            return v.clone();
        }
        let v = read.await;
        *last = Some((Instant::now(), v.clone()));
        v
    }
}

#[derive(Default)]
pub(super) struct Cache {
    node: Slot<NodeLoad>,
    nodes: Slot<Vec<NodeStatus>>,
}

impl Engine {
    /// `GET /v1/node` of the front, cached 5 s; `None` without a runtime or when it does not answer.
    pub async fn load(&self) -> Option<NodeLoad> {
        self.inner
            .node
            .node
            .get(async {
                let client = self.need().ok()?;
                client
                    .get_within("/v1/node", NODES_TIMEOUT)
                    .await
                    .ok()?
                    .data()
            })
            .await
    }

    /// `nodes()` cached 5 s for the callers that poll (the dashboard); a change shows within that time.
    pub async fn nodes_cached(&self) -> Option<Vec<NodeStatus>> {
        self.inner.node.nodes.get(self.nodes()).await
    }
}
