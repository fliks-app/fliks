//! A file subject names its version quality.
use fliks_server::events::subject::for_files;
use serde_json::json;
use sqlx::PgPool;

const QUALITIES: [&str; 2] = ["HDTV-1080p", "WEBDL-1080p"];

async fn media_with_two_versions(pool: &PgPool, dir: &std::path::Path) -> (i32, Vec<i32>) {
    fliks_server::db::migrate(pool).await.unwrap();
    std::fs::create_dir_all(dir).unwrap();
    let folder: i32 = sqlx::query_scalar(
        r#"WITH l AS (INSERT INTO libraries (name) VALUES ('l') RETURNING id)
           INSERT INTO library_folders ("libraryId", path) SELECT id, $1 FROM l RETURNING id"#,
    )
    .bind(dir.to_string_lossy().as_ref())
    .fetch_one(pool)
    .await
    .unwrap();
    let media: i32 = sqlx::query_scalar(
        r#"INSERT INTO media (title, type) VALUES ('Show', 'movie') RETURNING id"#,
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let info = json!({"video": [], "audio": [], "durationSeconds": 60.0, "subtitles": [
        {"streamIndex": 2, "codec": "subrip", "language": "eng", "forced": false,
         "hearingImpaired": false, "isImageBased": false}]});
    let mut files = vec![];
    for (i, q) in QUALITIES.iter().enumerate() {
        let rel = format!("f{i}.mkv");
        std::fs::write(dir.join(&rel), b"x").unwrap();
        files.push(
            sqlx::query_scalar(
                r#"INSERT INTO media_files ("mediaId", "relativePath", size, quality, "folderId", "streamInfo")
                   VALUES ($1, $2, 1, $3, $4, $5) RETURNING id"#,
            )
            .bind(media)
            .bind(rel)
            .bind(q)
            .bind(folder)
            .bind(&info)
            .fetch_one(pool)
            .await
            .unwrap(),
        );
    }
    (media, files)
}

#[sqlx::test(migrations = false)]
async fn a_file_subject_carries_its_version_quality(pool: PgPool) {
    let dir = std::env::temp_dir().join(format!("fliks-analyze-{}", std::process::id()));
    let (_, files) = media_with_two_versions(&pool, &dir).await;
    let subjects = for_files(&pool, &files).await.unwrap();
    let got: Vec<_> = files
        .iter()
        .map(|f| subjects[f].quality.as_deref())
        .collect();
    assert_eq!(got, QUALITIES.map(Some));
    std::fs::remove_dir_all(dir).unwrap();
}

#[sqlx::test(migrations = false)]
async fn an_analysis_enqueues_each_file_as_a_child_of_its_root(pool: PgPool) {
    use fliks_server::{
        config::Config,
        state::AppState,
        tasks::{self, NewTask, Origin},
    };
    let dir = std::env::temp_dir().join(format!("fliks-analyze-tasks-{}", std::process::id()));
    let (media, files) = media_with_two_versions(&pool, &dir).await;
    let st = AppState::new(
        pool.clone(),
        Config::from_lookup(|_| None),
        "0123456789abcdef0123456789abcdef",
    );
    tasks::spawn(&st);
    let new = NewTask::new("Analyze")
        .media(media, None)
        .payload(json!({"mediaId": media, "options": {"subtitleCache": true}}))
        .origin(Origin::manual(None));
    let root = tasks::enqueue(&st, new).await.unwrap().id;
    tasks::wait_for(&st, root).await.unwrap();
    let children: Vec<(String, Option<i64>, Option<i32>)> = sqlx::query_as(
        r#"SELECT kind, "parentId", "mediaFileId" FROM tasks WHERE kind = 'SubtitleExtract' ORDER BY "mediaFileId""#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let got: Vec<_> = children
        .iter()
        .map(|(k, p, f)| (k.as_str(), *p, *f))
        .collect();
    let want: Vec<_> = files
        .iter()
        .map(|f| ("SubtitleExtract", Some(root), Some(*f)))
        .collect();
    assert_eq!(got, want);
    std::fs::remove_dir_all(dir).unwrap();
}
