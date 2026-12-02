//! The one reader of the front's own `GET /v1/node` (the dashboard's load, versions and egress counter).
use super::{Engine, calls::NODES_TIMEOUT};
use fliks_engine_core::api::NodeLoad;
use std::time::{Duration, Instant};

/// How long one read answers every caller: the KPI, the egress sampler and the metrics scrape.
const FRESH: Duration = Duration::from_secs(5);

/// The last read, failed ones included, so a down engine is not polled by every caller.
#[derive(Default)]
pub(super) struct Cache(tokio::sync::Mutex<Option<(Instant, Option<NodeLoad>)>>);

impl Engine {
    /// `GET /v1/node` of the front, cached 5 s; `None` without a runtime or when it does not answer.
    pub async fn load(&self) -> Option<NodeLoad> {
        let mut last = self.inner.node.0.lock().await;
        if let Some((at, load)) = last.as_ref()
            && at.elapsed() < FRESH
        {
            return load.clone();
        }
        let load = match self.need() {
            Ok(client) => client
                .get_within("/v1/node", NODES_TIMEOUT)
                .await
                .ok()
                .and_then(|r| r.data()),
            Err(_) => None,
        };
        *last = Some((Instant::now(), load.clone()));
        load
    }
}
