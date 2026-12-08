//! `Rescan`, `Analyze` and `SubtitleExtract`: one media's disk pass, its analysis and a file's subtitle cache.
use crate::{
    events::{DomainEvent, SseEvent},
    ingest::{
        load_media, post_import,
        rescan::{self, Analyze},
    },
    media::write::artwork::auto::{When, fill},
    tasks::{
        TaskCtx, TaskError,
        kinds::{Exemption, Kind},
        model::{TaskRow, engine_priority},
    },
};
use fliks_engine_core::api::{JobKind, JobRequest, MediaInfo, MediaRef};
use futures_util::FutureExt;
use serde_json::{Value, json};

fn media_id(row: &TaskRow) -> Result<i32, TaskError> {
    row.media_id
        .ok_or_else(|| TaskError::Failed(format!("task {} has no media", row.id)))
}

async fn rescan_body(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let st = &ctx.st;
    let id = media_id(&ctx.row)?;
    let force = ctx.row.payload["force"].as_bool().unwrap_or(false);
    let opts = rescan::Opts {
        force,
        folder_gone: ctx.row.payload["folderGone"]
            .as_i64()
            .and_then(|f| i32::try_from(f).ok()),
        add_new: ctx.row.payload["addNew"].as_bool().unwrap_or(true),
    };
    // A child of a bulk rescan stays silent: one toast per media would flood the caller.
    let user = ctx
        .row
        .origin_user_id
        .filter(|_| ctx.row.payload["bulk"] != true);
    let media = load_media(&st.db, id)
        .await?
        .ok_or_else(|| TaskError::Failed(format!("media {id} is gone")))?;
    let title = media.title.clone();
    if let Some(user) = user {
        st.hub.emit_to_user(
            user,
            SseEvent::RescanStarted {
                media_id: i64::from(id),
                title: title.clone(),
            },
        );
    }
    let guard = st.ingest.media.lock(id).await;
    let r = rescan::rescan_files_with(st, &guard, id, opts).await;
    drop(guard);
    if r.is_ok() {
        fill(st, id, When::Rescan).await;
    }
    match r {
        Ok(c) => {
            if let Some(user) = user {
                st.hub.emit_to_user(
                    user,
                    SseEvent::RescanCompleted {
                        media_id: i64::from(id),
                        title,
                        added: c.added,
                        removed: c.removed,
                        updated: c.updated,
                        subtitle_removed_missing: Some(c.subtitle_removed_missing),
                        subtitle_removed_duplicates: Some(c.subtitle_removed_duplicates),
                    },
                );
            }
            if let Some(lib) = media.library_id {
                st.hub.emit_domain(DomainEvent::LibraryScanCompleted {
                    library_id: i64::from(lib),
                    added: c.added,
                    updated: c.updated,
                });
            }
            post_import::scan_sources(st, id).await;
            Ok(Some(
                json!({"added": c.added, "removed": c.removed, "updated": c.updated}),
            ))
        }
        Err(e) => {
            if let Some(user) = user {
                st.hub.emit_to_user(
                    user,
                    SseEvent::RescanFailed {
                        media_id: i64::from(id),
                        title,
                        error: e.text(),
                    },
                );
            }
            Err(TaskError::Failed(e.text()))
        }
    }
}

async fn analyze_body(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let id = media_id(&ctx.row)?;
    let options: Analyze = serde_json::from_value(ctx.row.payload["options"].clone())
        .map_err(|e| TaskError::Failed(e.to_string()))?;
    let children = rescan::analyze(&ctx, id, options).await?;
    Ok(Some(json!({"counts": {"total": children}})))
}

/// A joined rescan does what either request asked: it forces if one forces, adds new files if one adds them, and
/// keeps the folder a watch found gone.
fn merge_rescan(old: &Value, new: &Value) -> Value {
    let mut out = new.clone();
    out["force"] = json!(old["force"] == true || new["force"] == true);
    out["addNew"] = json!(old["addNew"] != false || new["addNew"] != false);
    if new["folderGone"].is_null() {
        out["folderGone"] = old["folderGone"].clone();
    }
    out
}

/// A joined analysis does what either request asked.
fn merge_analyze(old: &Value, new: &Value) -> Value {
    let on = |k: &str| old["options"][k] == true || new["options"][k] == true;
    json!({
        "mediaId": new["mediaId"],
        "options": {"sprites": on("sprites"), "crop": on("crop"), "subtitleCache": on("subtitleCache")},
    })
}

fn subtitle_request(row: &TaskRow) -> Result<JobRequest, String> {
    let p = &row.payload;
    let info: MediaInfo = serde_json::from_value(p["info"].clone()).map_err(|e| e.to_string())?;
    let file = p["fileId"].as_u64().ok_or("payload has no fileId")?;
    let path = p["path"].as_str().ok_or("payload has no path")?;
    Ok(JobRequest {
        kind: JobKind::SubtitleExtract { info },
        media: MediaRef {
            media_file_id: u32::try_from(file).map_err(|e| e.to_string())?,
            path: path.to_owned(),
        },
        priority: Some(engine_priority(row.priority)),
        force: true,
    })
}

fn id_of(p: &Value, key: &str) -> String {
    p[key].as_i64().unwrap_or_default().to_string()
}

pub fn kinds() -> Vec<Kind> {
    let rescan = Kind {
        body: Some(|ctx| rescan_body(ctx).boxed()),
        lane: |_, p| match p["bulk"].as_bool() {
            Some(true) => "rescan".to_owned(),
            _ => format!("rescan:{}", id_of(p, "mediaId")),
        },
        dedupe: |p| Some(format!("rescan:{}", id_of(p, "mediaId"))),
        merge: merge_rescan,
        // A request that meets a running rescan runs again after it: a removal a watch asked for is not lost.
        dup: crate::tasks::kinds::Duplicates {
            running: crate::tasks::kinds::Dup::Rerun,
            ..Kind::server("", "").dup
        },
        exemption: Exemption::WhenManual,
        activity: Some(|r| {
            Some({
                (
                    "Rescan".to_owned(),
                    format!("Rescan:{}", r.media_id.unwrap_or_default()),
                )
            })
        }),
        ..Kind::server("Rescan", "library")
    };
    let analyze = Kind {
        body: Some(|ctx| analyze_body(ctx).boxed()),
        lane: |_, p| format!("analyze:{}", id_of(p, "mediaId")),
        dedupe: |p| Some(format!("analyze:{}", id_of(p, "mediaId"))),
        merge: merge_analyze,
        exemption: Exemption::WhenManual,
        dup: crate::tasks::kinds::Duplicates {
            route: crate::tasks::kinds::Dup::Join,
            running: crate::tasks::kinds::Dup::Join,
            ..Kind::server("", "").dup
        },
        activity: Some(|r| {
            Some({
                (
                    "Analyze".to_owned(),
                    format!("Analyze:{}", r.media_id.unwrap_or_default()),
                )
            })
        }),
        unit: Some("jobs"),
        ..Kind::server("Analyze", "library")
    };
    let extract = Kind {
        request: Some(subtitle_request),
        done: Some(|_, _| async { Ok(None) }.boxed()),
        dedupe: |p| Some(format!("subtitle-extract:{}", id_of(p, "fileId"))),
        activity: Some(|r| {
            Some({
                (
                    "SubtitleExtract".to_owned(),
                    format!("SubtitleExtract:{}", r.media_file_id.unwrap_or_default()),
                )
            })
        }),
        ..Kind::engine("SubtitleExtract", "subtitles")
    };
    vec![rescan, analyze, extract]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_joined_rescan_keeps_the_folder_a_watch_found_gone_and_what_either_asked() {
        let watch =
            json!({"mediaId": 5, "force": false, "bulk": true, "addNew": false, "folderGone": 3});
        let manual = json!({"mediaId": 5, "force": true});
        let m = merge_rescan(&manual, &watch);
        assert_eq!(
            (
                m["force"].clone(),
                m["addNew"].clone(),
                m["folderGone"].clone()
            ),
            (json!(true), json!(true), json!(3))
        );
        let m = merge_rescan(&watch, &manual);
        assert_eq!(
            (
                m["force"].clone(),
                m["addNew"].clone(),
                m["folderGone"].clone()
            ),
            (json!(true), json!(true), json!(3))
        );
    }
}
