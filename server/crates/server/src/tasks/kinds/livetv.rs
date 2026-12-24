//! Live TV syncs: one task per source, so two sources sync side by side and one never twice.
use super::{Dup, Duplicates, Exemption, Kind};
use crate::{
    livetv,
    tasks::{OriginKind, TaskError, model::band},
};
use futures_util::FutureExt;
use serde_json::Value;

fn id_of(payload: &Value, field: &str) -> Result<i32, TaskError> {
    payload[field]
        .as_i64()
        .and_then(|i| i32::try_from(i).ok())
        .ok_or_else(|| TaskError::Failed(format!("payload has no {field}")))
}

fn flight(kind: &str, id: &Value) -> (String, String) {
    (kind.to_owned(), format!("{kind}:{id}"))
}

fn source_lane(kind: &str, p: &Value) -> String {
    p["sourceId"]
        .as_i64()
        .map_or_else(|| kind.to_owned(), |i| format!("{kind}:{i}"))
}

fn guide_lane(kind: &str, p: &Value) -> String {
    p["guideSourceId"]
        .as_i64()
        .map_or_else(|| kind.to_owned(), |i| format!("{kind}:{i}"))
}

fn base(name: &'static str) -> Kind {
    Kind {
        priority: band::USER,
        legacy_producer: true,
        exemption: Exemption::WhenManual,
        dup: Duplicates {
            tick: Dup::Ignore,
            route: Dup::Refuse,
            running: Dup::Refuse,
        },
        ..Kind::server(name, "livetv")
    }
}

pub fn kinds() -> Vec<Kind> {
    let source = Kind {
        body: Some(|ctx| {
            async move {
                let id = id_of(&ctx.row.payload, "sourceId")?;
                let manual = ctx.row.origin_kind == OriginKind::Manual;
                livetv::sync::task_body(&ctx.st, id, manual)
                    .await
                    .map_err(TaskError::Failed)
            }
            .boxed()
        }),
        activity: Some(|r| Some(flight("LiveTvSourceSync", &r.payload["sourceId"]))),
        lane: source_lane,
        dedupe: |p| {
            p["sourceId"]
                .as_i64()
                .map(|i| format!("LiveTvSourceSync:{i}"))
        },
        ..base("LiveTvSourceSync")
    };
    let guide = Kind {
        body: Some(|ctx| {
            async move {
                let id = id_of(&ctx.row.payload, "guideSourceId")?;
                livetv::guide::task_body(&ctx.st, id)
                    .await
                    .map_err(TaskError::Failed)
            }
            .boxed()
        }),
        activity: Some(|r| Some(flight("LiveTvGuideSync", &r.payload["guideSourceId"]))),
        lane: guide_lane,
        dedupe: |p| {
            p["guideSourceId"]
                .as_i64()
                .map(|i| format!("LiveTvGuideSync:{i}"))
        },
        ..base("LiveTvGuideSync")
    };
    let import = Kind {
        body: Some(|ctx| async move { livetv::recordings::import::run(&ctx).await }.boxed()),
        on_end: Some(|st, ended| {
            async move { livetv::recordings::import::ended(&st, ended).await }.boxed()
        }),
        dedupe: |p| p["recordingId"].as_i64().map(|i| format!("recording:{i}")),
        dup: Duplicates {
            tick: Dup::Ignore,
            route: Dup::Ignore,
            running: Dup::Ignore,
        },
        priority: band::NORMAL,
        legacy_producer: false,
        stoppable: false,
        exemption: Exemption::Always,
        retry_delays: livetv::recordings::import::RETRIES,
        ..base("LiveTvRecordingImport")
    };
    vec![source, guide, import]
}
