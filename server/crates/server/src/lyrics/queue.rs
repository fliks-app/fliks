//! The lyrics sweep: the fetches themselves are `LyricsFetch` tasks (`docs/spec/music.md` rule 69).
use super::providers;
use crate::state::AppState;
use std::time::Duration;

const FIRST_SWEEP: Duration = Duration::from_secs(300);
const SWEEP_EVERY: Duration = Duration::from_secs(6 * 3600);

/// Queues the tracks the providers failed on or never answered, now and every few hours.
pub fn spawn_sweep(st: AppState) {
    if crate::jobs::cron_disabled() {
        return;
    }
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_SWEEP).await;
        loop {
            providers::enqueue_missing(&st, None).await;
            tokio::time::sleep(SWEEP_EVERY).await;
        }
    });
}
