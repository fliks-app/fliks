//! The scheduler family: the names `commands` carried. Two run as server kinds, the rest stay external
//! until the batch that moves their writers.
use super::{Dup, Duplicates, Exemption, Kind, Restart};
use crate::tasks::{TaskError, model::band};
use futures_util::FutureExt;

/// `(name, category, label key)` of the kinds still written by legacy code.
const EXTERNAL: &[(&str, &str, &str)] = &[
    ("RefreshMetadata", "library", "system.cmd_refresh_metadata"),
    ("UpdatePlugins", "maintenance", "system.cmd_update_plugins"),
    ("SubtitleSearch", "subtitles", "system.cmd_subtitle_search"),
    (
        "SubtitleUpgrade",
        "subtitles",
        "system.cmd_subtitle_upgrade",
    ),
    (
        "AcquisitionSweep",
        "acquisition",
        "system.cmd_acquisition_sweep",
    ),
    ("MediaCleanup", "maintenance", "system.cmd_media_cleanup"),
    ("FollowRefresh", "maintenance", "system.cmd_follow_refresh"),
    (
        "PodcastRefresh",
        "maintenance",
        "system.cmd_podcast_refresh",
    ),
    ("LiveTvSourceRefresh", "livetv", "liveTv.jobs.sourceRefresh"),
    ("LiveTvGuideRefresh", "livetv", "liveTv.jobs.guideRefresh"),
    ("LiveTvGuidePrune", "livetv", "liveTv.jobs.guidePrune"),
    ("LiveTvSourceSync", "livetv", "tasks.kind.LiveTvSourceSync"),
    ("LiveTvGuideSync", "livetv", "tasks.kind.LiveTvGuideSync"),
    ("RescanAll", "library", "tasks.kind.RescanAll"),
    (
        "RefreshMissingMetadata",
        "library",
        "tasks.kind.RefreshMissingMetadata",
    ),
    (
        "RescanMissingFiles",
        "library",
        "tasks.kind.RescanMissingFiles",
    ),
    ("GenerateSprites", "library", "tasks.kind.GenerateSprites"),
    (
        "GenerateMissingSprites",
        "library",
        "tasks.kind.GenerateMissingSprites",
    ),
    ("DetectMarkers", "library", "tasks.kind.DetectMarkers"),
    (
        "DetectMissingMarkers",
        "library",
        "tasks.kind.DetectMissingMarkers",
    ),
    ("IntroDetection", "library", "tasks.kind.IntroDetection"),
    (
        "ImportWatchHistory",
        "import",
        "tasks.kind.ImportWatchHistory",
    ),
    (
        "ImportSeerrRequests",
        "import",
        "tasks.kind.ImportSeerrRequests",
    ),
    (
        "RescanStaleProbes",
        "library",
        "tasks.kind.RescanStaleProbes",
    ),
    (
        "FillMissingImages",
        "library",
        "tasks.kind.FillMissingImages",
    ),
    ("RatingsBackfill", "library", "tasks.kind.RatingsBackfill"),
    ("OrphanImport", "import", "tasks.kind.OrphanImport"),
];

fn name_key(_: &serde_json::Value) -> Option<String> {
    Some("backup".to_owned())
}

/// A joined backup prunes when either request does.
fn merge_backup(old: &serde_json::Value, new: &serde_json::Value) -> serde_json::Value {
    let prunes = |v: &serde_json::Value| v["prune"].as_bool() != Some(false);
    serde_json::json!({ "prune": prunes(old) || prunes(new) })
}

pub fn kinds() -> Vec<Kind> {
    let backup = Kind {
        body: Some(|ctx| {
            async move {
                crate::jobs::bodies::run_task(&ctx.st, &ctx.row.kind, &ctx.row.payload)
                    .await
                    .map_err(TaskError::Failed)
            }
            .boxed()
        }),
        lane: |_, _| "backup".to_owned(),
        dedupe: name_key,
        merge: merge_backup,
        priority: band::USER,
        exemption: Exemption::Always,
        dup: Duplicates {
            tick: Dup::Ignore,
            route: Dup::Refuse,
            running: Dup::Join,
        },
        on_restart: Restart::Fail,
        ..Kind::server("Backup", "maintenance", "system.cmd_backup")
    };
    let refresh_sources = Kind {
        body: backup.body,
        dedupe: |_| Some("RefreshPluginSources".to_owned()),
        ..Kind::server(
            "RefreshPluginSources",
            "maintenance",
            "system.cmd_refresh_plugin_sources",
        )
    };
    let mut out = vec![backup, refresh_sources];
    out.extend(
        EXTERNAL
            .iter()
            .map(|&(name, category, label)| Kind::external(name, category, label)),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_joined_backup_prunes_when_either_request_does() {
        let (keep, prune) = (serde_json::json!({"prune": false}), serde_json::json!({}));
        assert_eq!(merge_backup(&keep, &keep)["prune"], false);
        assert_eq!(merge_backup(&keep, &prune)["prune"], true);
    }

    #[test]
    fn every_core_job_is_a_kind() {
        for name in [
            "Backup",
            "RefreshPluginSources",
            "RefreshMetadata",
            "LiveTvGuidePrune",
        ] {
            assert!(kinds().iter().any(|k| k.name == name));
            assert!(crate::jobs::is_core(name));
        }
    }
}
