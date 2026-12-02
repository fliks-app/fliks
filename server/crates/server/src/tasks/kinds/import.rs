//! The import family: orphan scans, library and plugin imports, and the follow-ups an import enqueues.
use super::{Dup, Duplicates, Exemption, Kind, Limit, Restart};
use crate::{
    ingest::{disk, post_import},
    libraries::watch,
    tasks::model::band,
};
use futures_util::FutureExt;
use serde_json::Value;

fn key_of(p: &Value) -> Option<String> {
    p["key"].as_str().map(str::to_owned)
}

/// A joined enrichment keeps the payload it was queued with.
fn keep_old(old: &Value, _: &Value) -> Value {
    old.clone()
}

/// An in-place library import resumes after a restart (it skips what is linked); a transfer or a plugin call fails.
fn resumes_in_place(p: &Value) -> bool {
    p["source"] == "library" && p["item"]["transfer"].is_null() && p["item"]["reorganize"] != true
}

fn import_lane(_: &str, p: &Value) -> String {
    p["lane"].as_str().unwrap_or("import").to_owned()
}

fn settle_lane(_: &str, p: &Value) -> String {
    match p["mediaType"].as_str() {
        Some(t @ ("book" | "album")) => format!("settle-{t}:{}", p["mediaId"]),
        _ => "settle".to_owned(),
    }
}

const JOIN: Duplicates = Duplicates {
    tick: Dup::Join,
    route: Dup::Join,
    running: Dup::Join,
};

pub fn kinds() -> Vec<Kind> {
    let scan = Kind {
        body: Some(|ctx| async move { disk::scan_task(ctx).await }.boxed()),
        lane: |_, _| "scan-dir".to_owned(),
        dedupe: |p| Some(format!("orphan-scan:{}", p["path"].as_str()?)),
        priority: band::USER,
        dup: JOIN,
        on_restart: Restart::Fail,
        legacy_producer: false,
        ..Kind::server("OrphanScan", "import", "tasks.kind.OrphanScan")
    };
    let library = Kind {
        body: Some(|ctx| async move { disk::batch_task(ctx).await }.boxed()),
        lane: |_, p| format!("library-import:{}", p["libraryId"]),
        priority: band::USER,
        pausable: true,
        dup: JOIN,
        legacy_producer: false,
        unit: Some("titles"),
        main_phase: Some("import"),
        ..Kind::server("LibraryImport", "import", "tasks.kind.LibraryImport")
    };
    let import = Kind {
        body: Some(|ctx| async move { post_import::import_task(ctx).await }.boxed()),
        lane: import_lane,
        dedupe: key_of,
        limit: Limit::One,
        priority: band::PROGRAMME,
        exemption: Exemption::WhenDownload,
        exempt_inherited: false,
        dup: JOIN,
        resumes: resumes_in_place,
        legacy_producer: false,
        ..Kind::server("Import", "import", "tasks.kind.Import")
    };
    let watch = Kind {
        body: Some(|ctx| async move { watch::body::run(ctx).await }.boxed()),
        lane: |_, p| format!("watch:{}", p["folderId"]),
        dedupe: |p| Some(format!("watch:{}", p["folderId"].as_i64()?)),
        merge: watch::body::merge,
        priority: band::PROGRAMME,
        pausable: true,
        dup: Duplicates {
            tick: Dup::Ignore,
            route: Dup::Ignore,
            running: Dup::Ignore,
        },
        release_key_at_children: true,
        legacy_producer: false,
        unit: Some("titles"),
        main_phase: Some("import"),
        ..Kind::server("WatchSync", "import", "tasks.kind.WatchSync")
    };
    let volume = Kind {
        body: Some(|ctx| async move { crate::requests::series::volume_task(ctx).await }.boxed()),
        lane: import_lane,
        dedupe: key_of,
        priority: band::PROGRAMME,
        exemption: Exemption::WhenDownload,
        exempt_inherited: false,
        dup: JOIN,
        retry_delays: &[60, 300],
        legacy_producer: false,
        ..Kind::server("VolumeImport", "import", "tasks.kind.VolumeImport")
    };
    let enrich = Kind {
        body: Some(|ctx| async move { post_import::enrich_task(ctx).await }.boxed()),
        lane: |_, _| "enrich".to_owned(),
        dedupe: |p| Some(format!("enrich:{}", p["fileId"].as_i64()?)),
        priority: band::PROGRAMME,
        dup: JOIN,
        merge: keep_old,
        retry_delays: &[60, 600, 3600, 21_600, 86_400],
        legacy_producer: false,
        ..Kind::server("Enrich", "import", "tasks.kind.Enrich")
    };
    let settle = Kind {
        body: Some(|ctx| async move { post_import::settle_task(ctx).await }.boxed()),
        lane: settle_lane,
        dedupe: |p| Some(format!("settle:{}", p["mediaId"].as_i64()?)),
        priority: band::PROGRAMME,
        dup: Duplicates {
            tick: Dup::Rerun,
            route: Dup::Rerun,
            running: Dup::Rerun,
        },
        rearms: true,
        internal: true,
        legacy_producer: false,
        ..Kind::server("Settle", "import", "tasks.kind.Settle")
    };
    let search = Kind {
        body: Some(|ctx| {
            async move { crate::subtitles::scheduler::search_file_task(ctx).await }.boxed()
        }),
        lane: |_, _| "subtitle-search".to_owned(),
        dedupe: |p| Some(format!("subtitle-search:{}", p["fileId"].as_i64()?)),
        priority: band::PROGRAMME,
        dup: JOIN,
        activity: Some(|row| {
            (
                "SubtitleSearch".to_owned(),
                format!("SubtitleSearch:{}", row.payload["fileId"]),
            )
        }),
        legacy_producer: false,
        ..Kind::server(
            "SubtitleSearchFile",
            "subtitles",
            "tasks.kind.SubtitleSearchFile",
        )
    };
    let sync = Kind {
        body: Some(|ctx| async move { post_import::auto_sync_task(ctx).await }.boxed()),
        lane: |_, _| "subtitle-sync".to_owned(),
        limit: Limit::N(2),
        dedupe: |p| Some(format!("sync:{}", p["subtitleId"].as_i64()?)),
        priority: band::PROGRAMME,
        dup: JOIN,
        legacy_producer: false,
        ..Kind::server(
            "SubtitleAutoSync",
            "subtitles",
            "tasks.kind.SubtitleAutoSync",
        )
    };
    let images = Kind {
        body: Some(|ctx| async move { post_import::images_task(ctx).await }.boxed()),
        lane: |_, p| format!("metadata:{}", p["provider"].as_str().unwrap_or("")),
        dedupe: |p| Some(format!("images:{}", p["mediaId"].as_i64()?)),
        priority: band::PROGRAMME,
        dup: JOIN,
        on_restart: Restart::Fail,
        legacy_producer: false,
        ..Kind::server("MediaImages", "import", "tasks.kind.MediaImages")
    };
    let credits = Kind {
        body: Some(|ctx| async move { post_import::credits_task(ctx).await }.boxed()),
        lane: |_, p| format!("metadata:{}", p["provider"].as_str().unwrap_or("")),
        dedupe: |p| Some(format!("credits:{}", p["mediaId"].as_i64()?)),
        priority: band::PROGRAMME,
        dup: JOIN,
        on_restart: Restart::Fail,
        legacy_producer: false,
        ..Kind::server("MediaCredits", "import", "tasks.kind.MediaCredits")
    };
    let artwork = Kind {
        body: Some(|ctx| async move { post_import::artwork_task(ctx).await }.boxed()),
        lane: |_, _| "artwork".to_owned(),
        dedupe: |p| Some(format!("artwork:{}", p["mediaId"].as_i64()?)),
        priority: band::PROGRAMME,
        dup: JOIN,
        legacy_producer: false,
        ..Kind::server("ArtworkFill", "import", "tasks.kind.ArtworkFill")
    };
    vec![
        scan, library, import, watch, volume, enrich, settle, search, sync, images, credits,
        artwork,
    ]
}
