//! The scheduler family: the names `commands` carried, run as server kinds.
use super::{Dup, Duplicates, Exemption, Kind, Restart};
use crate::tasks::model::band;
use futures_util::FutureExt;

/// A scheduled-job kind: its own lane, one at a time, one active task per name.
macro_rules! job {
    ($name:literal, $category:literal) => {
        Kind {
            body: Some(|ctx| crate::jobs::bodies::run_task(ctx).boxed()),
            dedupe: |_| Some($name.to_owned()),
            legacy_producer: true,
            ..Kind::server($name, $category)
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
        ..job!("Backup", "maintenance")
    };
    let bulk = |kind: Kind| Kind {
        pausable: true,
        ..kind
    };
    // The body stops at a chunk boundary, never mid-chunk.
    let fanout = |kind: Kind| Kind {
        cooperative: true,
        ..bulk(kind)
    };
    let boot = |kind: Kind| Kind {
        priority: band::BACKGROUND,
        ..kind
    };
    vec![
        backup,
        job!("RefreshPluginSources", "maintenance"),
        fanout(job!("RefreshMetadata", "library")),
        Kind {
            // An install cut halfway leaves a plugin half written.
            stoppable: false,
            on_restart: Restart::Fail,
            ..job!("UpdatePlugins", "maintenance")
        },
        bulk(job!("SubtitleSearch", "subtitles")),
        bulk(job!("SubtitleUpgrade", "subtitles")),
        job!("LyricsSearch", "library"),
        job!("AcquisitionSweep", "acquisition"),
        job!("MediaCleanup", "maintenance"),
        job!("FollowRefresh", "maintenance"),
        job!("PodcastRefresh", "maintenance"),
        job!("LiveTvSourceRefresh", "livetv"),
        job!("LiveTvGuideRefresh", "livetv"),
        job!("LiveTvGuidePrune", "livetv"),
        fanout(job!("RescanAll", "library")),
        fanout(job!("RefreshMissingMetadata", "library")),
        fanout(job!("RescanMissingFiles", "library")),
        fanout(job!("GenerateSprites", "library")),
        fanout(job!("GenerateMissingSprites", "library")),
        fanout(job!("DetectMarkers", "library")),
        fanout(job!("DetectMissingMarkers", "library")),
        boot(fanout(job!("RescanStaleProbes", "library"))),
        boot(job!("FillMissingImages", "library")),
        boot(job!("RatingsBackfill", "library")),
    ]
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
