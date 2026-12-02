//! The import family: orphan scans, library and plugin imports, and the follow-ups an import enqueues.
use super::{Dup, Duplicates, Exemption, Kind, Limit, Restart};
use crate::{
    ingest::{disk, post_import},
    libraries::watch,
    tasks::model::{TaskRow, band},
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

/// A library import joined by another request keeps its own and gains the files it lacked; a
/// side naming no file walks the folder (rule 72a). A plugin call is replaced.
fn import_merge(old: &Value, new: &Value) -> Value {
    if old["source"] != "library" {
        return new.clone();
    }
    let mut out = old.clone();
    union_watch(&mut out, new);
    let more = new.pointer("/item/files").and_then(Value::as_array);
    if let Some(files) = out.pointer_mut("/item/files").and_then(Value::as_array_mut) {
        match more {
            Some(more) if !files.is_empty() && !more.is_empty() => {
                for f in more {
                    if !files.iter().any(|o| o["filePath"] == f["filePath"]) {
                        files.push(f.clone());
                    }
                }
            }
            _ => files.clear(),
        }
    }
    out
}

/// The watch stamp (`watch.files`: rel, size, mtime) of either side survives a join, with the incomplete gate it
/// marks: a manual import that joins a watch one is checked like it, and a second burst loses nothing.
fn union_watch(out: &mut Value, new: &Value) {
    let Some(w) = new.get("watch").filter(|w| w.is_object()) else {
        return;
    };
    let mut files: Vec<Value> = out
        .pointer("/watch/files")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for f in w["files"].as_array().into_iter().flatten() {
        if !files.iter().any(|o| o["rel"] == f["rel"]) {
            files.push(f.clone());
        }
    }
    let folder = out
        .pointer("/watch/folderId")
        .unwrap_or(&w["folderId"])
        .clone();
    out["watch"] = serde_json::json!({"folderId": folder, "files": files});
}

/// An in-place library import whose body did not end resumes after a restart (it skips what is linked); a
/// transfer, a reorganize or a plugin call fails, and a body that ended only waits for its follow-ups.
fn resumes_in_place(row: &TaskRow) -> bool {
    let (p, item) = (&row.payload, &row.payload["item"]);
    row.phase.as_deref() != Some("children")
        && p["source"] == "library"
        && item.is_object()
        && item["transfer"].is_null()
        && item["reorganize"] != true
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
        activity: Some(|r| {
            let id = format!("OrphanScan:{}", r.payload["path"].as_str()?);
            Some(("OrphanScan".to_owned(), id))
        }),
        ..Kind::server("OrphanScan", "import", "tasks.kind.OrphanScan")
    };
    let library = Kind {
        body: Some(|ctx| async move { disk::batch_task(ctx).await }.boxed()),
        lane: |_, p| format!("library-import:{}", p["libraryId"]),
        priority: band::USER,
        pausable: true,
        dup: JOIN,
        unit: Some("titles"),
        main_phase: Some("import"),
        stop_note: Some("tasks.stop_note.LibraryImport"),
        on_end: Some(disk::batch_ended),
        rollup: Some(disk::title_rollup),
        activity: Some(|r| Some(("OrphanImport".to_owned(), format!("OrphanImport:{}", r.id)))),
        ..Kind::server("LibraryImport", "import", "tasks.kind.LibraryImport")
    };
    let import = Kind {
        body: Some(|ctx| async move { crate::plugins::ingest::task(ctx).await }.boxed()),
        lane: import_lane,
        dedupe: key_of,
        limit: Limit::One,
        priority: band::PROGRAMME,
        exemption: Exemption::WhenDownload,
        exempt_inherited: false,
        dup: JOIN,
        on_restart: Restart::Fail,
        ..Kind::server("Import", "import", "tasks.kind.Import")
    };
    let title = Kind {
        body: Some(|ctx| async move { disk::import_item_task(&ctx).await }.boxed()),
        lane: import_lane,
        dedupe: key_of,
        priority: band::PROGRAMME,
        // A request that arrives while the body runs is a rerun carrying its files (D6), so a second burst loses none.
        dup: Duplicates {
            tick: Dup::Join,
            route: Dup::Join,
            running: Dup::Rerun,
        },
        cooperative: true,
        release_key_at_children: true,
        on_end: Some(watch::ended),
        merge: import_merge,
        resumes: resumes_in_place,
        // Only a folder of a library import was an activity entry.
        activity: Some(|r| {
            let id = format!("OrphanImport:{}:{}", r.parent_id?, r.id);
            Some(("OrphanImport".to_owned(), id))
        }),
        ..Kind::server("LibraryTitle", "import", "tasks.kind.LibraryTitle")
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
        on_end: Some(|st, ended| {
            Box::pin(async move {
                st.ingest.queue.refresh(&st, None, None).await;
                watch::ended(st, ended).await;
            })
        }),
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
        ..Kind::server("VolumeImport", "import", "tasks.kind.VolumeImport")
    };
    let enrich = Kind {
        body: Some(|ctx| async move { post_import::enrich_task(ctx).await }.boxed()),
        lane: |_, _| "enrich".to_owned(),
        dedupe: |p| Some(format!("enrich:{}", p["fileId"].as_i64()?)),
        priority: band::PROGRAMME,
        dup: JOIN,
        merge: keep_old,
        on_end: Some(post_import::enrich_ended),
        retry_delays: &[60, 600, 3600, 21_600, 86_400],
        activity: Some(|r| {
            let id = format!("PostImportEnrich:{}", r.payload["fileId"]);
            Some(("PostImportEnrich".to_owned(), id))
        }),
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
            Some({
                (
                    "SubtitleSearch".to_owned(),
                    format!("SubtitleSearch:{}", row.payload["fileId"]),
                )
            })
        }),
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
        ..Kind::server("MediaImages", "import", "tasks.kind.MediaImages")
    };
    let credits = Kind {
        body: Some(|ctx| async move { post_import::credits_task(ctx).await }.boxed()),
        lane: |_, p| format!("metadata:{}", p["provider"].as_str().unwrap_or("")),
        dedupe: |p| Some(format!("credits:{}", p["mediaId"].as_i64()?)),
        priority: band::PROGRAMME,
        dup: JOIN,
        ..Kind::server("MediaCredits", "import", "tasks.kind.MediaCredits")
    };
    let artwork = Kind {
        body: Some(|ctx| async move { post_import::artwork_task(ctx).await }.boxed()),
        lane: |_, _| "artwork".to_owned(),
        dedupe: |p| Some(format!("artwork:{}", p["mediaId"].as_i64()?)),
        priority: band::PROGRAMME,
        dup: JOIN,
        ..Kind::server("ArtworkFill", "import", "tasks.kind.ArtworkFill")
    };
    vec![
        scan, library, import, title, watch, volume, enrich, settle, search, sync, images, credits,
        artwork,
    ]
}

#[cfg(test)]
mod tests {
    use super::import_merge;
    use serde_json::json;

    #[test]
    fn a_joined_library_import_keeps_its_request_and_unions_the_files() {
        let item = |id: &str, files: &[&str]| {
            json!({"source": "library", "index": 0, "item": {"externalId": id,
                "files": files.iter().map(|f| json!({"filePath": f})).collect::<Vec<_>>()}})
        };
        let paths = |v: &serde_json::Value| {
            v["item"]["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["filePath"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let m = import_merge(&item("1", &["/a", "/b"]), &item("2", &["/b", "/c"]));
        assert_eq!(
            (m["item"]["externalId"].as_str(), paths(&m)),
            (Some("1"), vec!["/a".into(), "/b".into(), "/c".into()])
        );
        assert!(paths(&import_merge(&item("1", &["/a"]), &item("2", &[]))).is_empty());
        let plugin = json!({"source": "plugin", "n": 2});
        assert_eq!(
            import_merge(&json!({"source": "plugin", "n": 1}), &plugin),
            plugin
        );
    }
}
