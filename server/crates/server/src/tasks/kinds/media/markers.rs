//! Marker detection: one `IntroDetection` task per season.
use crate::tasks::{
    kinds::{Dup, Duplicates, Exemption, Kind},
    model::band,
};
use futures_util::FutureExt;
use serde_json::Value;

fn season(payload: &Value) -> i64 {
    payload["seasonId"].as_i64().unwrap_or_default()
}

pub fn kinds() -> Vec<Kind> {
    vec![Kind {
        body: Some(|ctx| crate::markers::run_intro_detection(ctx).boxed()),
        activity: Some(|row| {
            Some({
                let kind = row.kind.clone();
                let id = format!("{kind}:{}", season(&row.payload));
                (kind, id)
            })
        }),
        lane: |_, p| format!("markers:{}", season(p)),
        dedupe: |p| Some(format!("markers:{}", season(p))),
        priority: band::NORMAL,
        dup: Duplicates {
            tick: Dup::Ignore,
            route: Dup::Join,
            running: Dup::Ignore,
        },
        interruptible: true,
        exemption: Exemption::WhenManual,
        legacy_producer: true,
        retry_delays: &[10, 60],
        ..Kind::server("IntroDetection", "library")
    }]
}
