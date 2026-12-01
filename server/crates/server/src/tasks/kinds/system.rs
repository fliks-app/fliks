//! The scheduler family: the names `commands` carried, run as server kinds.
use super::{Dup, Duplicates, Exemption, Kind, Restart};
use crate::tasks::model::band;
use futures_util::FutureExt;

/// `(name, category, label key)` of the kinds whose writers are still outside the family.
const EXTERNAL: &[(&str, &str, &str)] = &[("OrphanImport", "import", "tasks.kind.OrphanImport")];

/// A scheduled-job kind: its own lane, one at a time, one active task per name.
macro_rules! job {
    ($name:literal, $category:literal, $label:literal) => {
        Kind {
            body: Some(|ctx| crate::jobs::bodies::run_task(ctx).boxed()),
            dedupe: |_| Some($name.to_owned()),
            ..Kind::server($name, $category, $label)
        }
    };
}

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
        ..job!("Backup", "maintenance", "system.cmd_backup")
    };
    let bulk = |kind: Kind| Kind {
        pausable: true,
        ..kind
    };
    let boot = |kind: Kind| Kind {
        priority: band::BACKGROUND,
        ..kind
    };
    let mut out = vec![
        backup,
        job!(
            "RefreshPluginSources",
            "maintenance",
            "system.cmd_refresh_plugin_sources"
        ),
        bulk(job!(
            "RefreshMetadata",
            "library",
            "system.cmd_refresh_metadata"
        )),
        Kind {
            on_restart: Restart::Fail,
            ..job!("UpdatePlugins", "maintenance", "system.cmd_update_plugins")
        },
        bulk(job!(
            "SubtitleSearch",
            "subtitles",
            "system.cmd_subtitle_search"
        )),
        bulk(job!(
            "SubtitleUpgrade",
            "subtitles",
            "system.cmd_subtitle_upgrade"
        )),
        job!(
            "AcquisitionSweep",
            "acquisition",
            "system.cmd_acquisition_sweep"
        ),
        job!("MediaCleanup", "maintenance", "system.cmd_media_cleanup"),
        job!("FollowRefresh", "maintenance", "system.cmd_follow_refresh"),
        job!(
            "PodcastRefresh",
            "maintenance",
            "system.cmd_podcast_refresh"
        ),
        job!("LiveTvSourceRefresh", "livetv", "liveTv.jobs.sourceRefresh"),
        job!("LiveTvGuideRefresh", "livetv", "liveTv.jobs.guideRefresh"),
        job!("LiveTvGuidePrune", "livetv", "liveTv.jobs.guidePrune"),
        bulk(job!("RescanAll", "library", "tasks.kind.RescanAll")),
        bulk(job!(
            "RefreshMissingMetadata",
            "library",
            "tasks.kind.RefreshMissingMetadata"
        )),
        bulk(job!(
            "RescanMissingFiles",
            "library",
            "tasks.kind.RescanMissingFiles"
        )),
        bulk(job!(
            "GenerateSprites",
            "library",
            "tasks.kind.GenerateSprites"
        )),
        bulk(job!(
            "GenerateMissingSprites",
            "library",
            "tasks.kind.GenerateMissingSprites"
        )),
        bulk(job!("DetectMarkers", "library", "tasks.kind.DetectMarkers")),
        bulk(job!(
            "DetectMissingMarkers",
            "library",
            "tasks.kind.DetectMissingMarkers"
        )),
        boot(bulk(job!(
            "RescanStaleProbes",
            "library",
            "tasks.kind.RescanStaleProbes"
        ))),
        boot(job!(
            "FillMissingImages",
            "library",
            "tasks.kind.FillMissingImages"
        )),
        boot(job!(
            "RatingsBackfill",
            "library",
            "tasks.kind.RatingsBackfill"
        )),
    ];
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
