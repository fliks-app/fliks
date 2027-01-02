//! Kinds of the stream part: seek-bar sprites, source scans and the stale re-probe of a file.
use crate::tasks::{
    TaskError, TaskRow,
    kinds::{Exemption, Kind},
    model::engine_priority,
};
use fliks_engine_core::api::{JobKind, JobRequest, JobResult, MediaInfo, MediaRef};
use futures_util::FutureExt;
use serde_json::{Value, json};

fn key(prefix: &str, payload: &Value) -> Option<String> {
    Some(format!("{prefix}:{}", payload["fileId"].as_i64()?))
}

/// The file, its path and its probed info, as the enqueuer stored them.
fn file_of(row: &TaskRow) -> Result<(MediaRef, MediaInfo), String> {
    let p = &row.payload;
    let id = p["fileId"].as_u64().ok_or("payload has no fileId")?;
    let path = p["path"].as_str().ok_or("payload has no path")?.to_owned();
    let info = serde_json::from_value(p["info"].clone()).map_err(|e| e.to_string())?;
    Ok((
        MediaRef {
            media_file_id: id as u32,
            path,
        },
        info,
    ))
}

fn sprite_request(row: &TaskRow) -> Result<JobRequest, String> {
    let (media, info) = file_of(row)?;
    Ok(JobRequest {
        kind: JobKind::Sprite { info },
        media,
        priority: Some(engine_priority(row.priority)),
        force: row.payload["force"].as_bool() == Some(true),
    })
}

fn scan_request(row: &TaskRow) -> Result<JobRequest, String> {
    let (media, info) = file_of(row)?;
    Ok(JobRequest {
        kind: JobKind::Scan { info },
        media,
        priority: Some(engine_priority(row.priority)),
        force: false,
    })
}

/// A joined request that forces a sprite forces the one already queued.
fn merge_sprite(old: &Value, new: &Value) -> Value {
    let forced = |v: &Value| v["force"].as_bool() == Some(true);
    let mut merged = new.clone();
    merged["force"] = json!(forced(old) || forced(new));
    merged
}

/// The joined scan keeps the payload its engine job was built from.
fn keep_old(old: &Value, _: &Value) -> Value {
    old.clone()
}

fn wrong_kind() -> TaskError {
    TaskError::Failed("engine answered another job kind".into())
}

pub fn kinds() -> Vec<Kind> {
    let sprite = Kind {
        request: Some(sprite_request),
        done: Some(|_, result| {
            async move {
                let JobResult::Sprite { sprite } = result else {
                    return Err(wrong_kind());
                };
                serde_json::to_value(sprite)
                    .map(Some)
                    .map_err(|e| TaskError::Failed(e.to_string()))
            }
            .boxed()
        }),
        activity: Some(|row| {
            Some({
                (
                    "GenerateSprite".to_owned(),
                    format!("GenerateSprite:{}", row.payload["fileId"]),
                )
            })
        }),
        dedupe: |p| key("sprite", p),
        merge: merge_sprite,
        // The running job reads the file as it was: a commit has just replaced it.
        outdates: |old, new| new["force"] == json!(true) && old != new,
        exemption: Exemption::WhenManual,
        interruptible: true,
        retry_delays: &[10, 60],
        ..Kind::engine("GenerateSprite", "library")
    };
    let scan = Kind {
        request: Some(scan_request),
        done: Some(|ctx, result| {
            async move {
                let JobResult::Scan { scan } = result else {
                    return Err(wrong_kind());
                };
                crate::stream::scan_done(&ctx.st, &ctx.row.payload, &scan)
                    .await
                    .map_err(TaskError::Failed)?;
                serde_json::to_value(scan)
                    .map(Some)
                    .map_err(|e| TaskError::Failed(e.to_string()))
            }
            .boxed()
        }),
        dedupe: |p| key("scan", p),
        merge: keep_old,
        interruptible: true,
        retry_delays: &[10, 60],
        ..Kind::engine("SourceScan", "library")
    };
    // A probe is an engine call, not a background job: a server body.
    let reprobe = Kind {
        body: Some(|ctx| async move { crate::stream::reprobe_task(ctx).await }.boxed()),
        dedupe: |p| key("reprobe", p),
        interruptible: true,
        ..Kind::server("Reprobe", "library")
    };
    vec![sprite, scan, reprobe]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::model::band;
    use fliks_engine_core::api::JobPriority;

    #[test]
    fn bands_map_to_engine_priorities() {
        assert_eq!(engine_priority(band::URGENT), JobPriority::High);
        assert_eq!(engine_priority(band::USER), JobPriority::High);
        assert_eq!(engine_priority(band::PROGRAMME), JobPriority::Normal);
        assert_eq!(engine_priority(band::NORMAL), JobPriority::Normal);
        assert_eq!(engine_priority(band::BACKGROUND), JobPriority::Low);
        assert_eq!(engine_priority(band::VERIFY), JobPriority::Low);
    }

    #[test]
    fn a_joined_sprite_keeps_force() {
        let (plain, forced) = (json!({"force": false}), json!({"force": true}));
        assert_eq!(merge_sprite(&forced, &plain)["force"], true);
        assert_eq!(merge_sprite(&plain, &forced)["force"], true);
        assert_eq!(merge_sprite(&plain, &plain)["force"], false);
    }
}
