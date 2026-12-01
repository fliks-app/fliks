//! The scheduler (`docs/spec/scheduler.md`): `/api/commands` over `tasks`, cron runner, core jobs, /api/commands*.
//! Other domains audit their work through `run_audited`.
mod audit;
pub(crate) mod bodies;
mod cron;
pub(crate) use cron::disabled as cron_disabled;
mod names;
mod routes;
mod runner;

pub use audit::{
    Command, Trigger, command_of, execute, fail, finish, insert_queued_with_body, mark_running,
    run_audited,
};
pub use cron::{parse as parse_cron, server_tz, spawn as spawn_cron};
pub use names::is_core;
pub use routes::{
    __path_clear_history, __path_list, __path_schedulers, __path_trigger, clear_history, list,
    router, schedulers, trigger,
};
pub use runner::{
    Claim, RESTORE, Running, fill_missing_images, ratings_backfill, rescan_stale_probes, spawn,
};
