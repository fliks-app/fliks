//! The worker family: leased optimize, karaoke and analysis jobs, and the batch root that enqueues them.
use super::{Dup, Duplicates, Executor, Exemption, Kind, Limit, Restart, replace};
use crate::{queue::offload::KIND, tasks::model::band};
use futures_util::FutureExt;
use serde_json::Value;

fn lane(kind: &str, _: &Value) -> String {
    match kind {
        "optimize" | "verify" => "optimize",
        KIND => KIND,
        _ => "karaoke",
    }
    .to_owned()
}

/// One active worker job per file across the optimize and karaoke kinds.
fn file_key(payload: &Value) -> Option<String> {
    Some(format!("file:{}", payload.get("mediaFileId")?.as_i64()?))
}

fn analysis_key(payload: &Value) -> Option<String> {
    Some(format!("{KIND}:{}", payload["key"].as_str()?))
}

/// A library's batch, or the one review and the one scheduled verification.
fn batch_scope(payload: &Value) -> Option<String> {
    match payload.get("libraryId").and_then(Value::as_i64) {
        Some(id) => Some(id.to_string()),
        None => payload.get("mode")?.as_str().map(str::to_owned),
    }
}

fn batch_key(payload: &Value) -> Option<String> {
    Some(format!("optimize-batch:{}", batch_scope(payload)?))
}

fn batch_lane(_: &str, payload: &Value) -> String {
    format!(
        "optimize-batch:{}",
        batch_scope(payload).unwrap_or_default()
    )
}

const JOIN: Duplicates = Duplicates {
    tick: Dup::Join,
    route: Dup::Join,
    running: Dup::Join,
};

fn job(name: &'static str, priority: i32) -> Kind {
    Kind {
        executor: Executor::Worker,
        lane,
        limit: Limit::Unlimited,
        dedupe: file_key,
        priority,
        interruptible: true,
        dup: JOIN,
        ..Kind::server(name, "optimize")
    }
}

pub fn kinds() -> Vec<Kind> {
    // Under a pause its task already runs, and waits for it.
    let analysis = Kind {
        dedupe: analysis_key,
        internal: true,
        exemption: Exemption::Always,
        ..job(KIND, band::NORMAL)
    };
    let batch = Kind {
        body: Some(|ctx| crate::queue::enqueue::batch(ctx).boxed()),
        lane: batch_lane,
        dedupe: batch_key,
        pausable: true,
        dup: JOIN,
        merge: replace,
        on_restart: Restart::Resume,
        ..Kind::server("OptimizeBatch", "optimize")
    };
    vec![
        batch,
        job("optimize", band::NORMAL),
        job("verify", band::VERIFY),
        job("separate", band::BACKGROUND),
        job("align", band::BACKGROUND),
        job("melody", band::BACKGROUND),
        analysis,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn worker_kinds_share_the_file_key_and_the_lanes() {
        let p = json!({"mediaFileId": 7});
        assert_eq!(file_key(&p).as_deref(), Some("file:7"));
        assert_eq!(lane("verify", &p), "optimize");
        assert_eq!(lane("melody", &p), "karaoke");
        assert_eq!(
            batch_key(&json!({"libraryId": 3})).as_deref(),
            Some("optimize-batch:3")
        );
    }
}
