//! Every integration test in one binary: each file would otherwise link the whole server on its own.
mod abs;
mod account_session;
mod analyze_activity;
mod annotations;
mod api_keys;
mod auth;
mod auth_routes;
mod backup_restore;
mod books_api;
mod books_reader;
mod books_refresh;
mod boxes;
mod cleanup_bulk;
mod client_kinds;
mod comics_api;
mod comics_pages;
mod db_role;
#[cfg(unix)]
mod db_start;
mod device_tokens;
mod email_devices;
mod email_google;
mod events_ticket;
mod fakes;
mod health;
mod heartbeat;
mod image_keys;
mod images;
mod importers;
mod item_pairs;
mod items;
mod karaoke;
mod karaoke_requests;
mod kobo;
mod kosync;
mod letterboxd;
mod libraries;
mod media;
mod media_servers;
mod metadata;
mod metadata_edit;
mod migrations;
mod migrations_worker_tasks;
mod music_api;
mod music_monitoring;
mod music_schema;
mod notifications;
mod oidc;
mod opds;
mod optimize;
mod party;
mod passkeys;
mod password_reset;
mod playback;
mod playlists;
mod plugins;
mod problems;
mod profiles;
mod push;
mod qoe;
mod ratings;
mod remote;
mod requests;
mod roles;
mod routes;
mod series_monitoring;
mod session;
mod settings;
mod shares;
mod smart_playlists;
mod social;
mod store_reads;
mod subsonic;
mod tasks_compat;
mod topology;
mod tvos_contract;
mod uad_books;
mod uad_mail;
mod uad_subs;
mod uad_trans;
mod users;

/// One `-- section: <name>` of the consolidated tasks migration, for the data-migration tests.
pub(crate) fn migration_section(name: &str) -> &'static str {
    const SQL: &str = include_str!("../../../../migrations/1789000001310_unified-tasks.sql");
    let marker = format!("-- section: {name}\n");
    let from = SQL.find(&marker).expect("section exists") + marker.len();
    let rest = &SQL[from..];
    &rest[..rest.find("\n-- section: ").unwrap_or(rest.len())]
}

/// The shape `book_merges` and `libraries` had before the domain-tasks section drops its columns.
pub(crate) async fn before_domain_tasks(pool: &sqlx::PgPool) {
    sqlx::raw_sql(
        r#"ALTER TABLE book_merges DROP CONSTRAINT "CK_book_merges_state";
           ALTER TABLE book_merges ADD COLUMN attempts int NOT NULL DEFAULT 0,
             ADD COLUMN "nextAttemptAt" timestamptz, ADD COLUMN "jobId" text;
           ALTER TABLE book_merges ADD CONSTRAINT "CK_book_merges_state"
             CHECK (state IN ('running', 'failed', 'retry', 'replace', 'done'));
           ALTER TABLE libraries ADD COLUMN "mergeM4bBackfill" int NOT NULL DEFAULT 0"#,
    )
    .execute(pool)
    .await
    .unwrap();
}

/// The server binary read at run time: a nextest archive runs it where `env!` baked another path.
fn server_bin() -> std::path::PathBuf {
    std::env::var_os("CARGO_BIN_EXE_fliks-server")
        .expect("cargo and nextest set CARGO_BIN_EXE_fliks-server")
        .into()
}

/// The comic archive child of the tests is the server binary Cargo built: nextest runs from an
/// extracted archive and gives the remapped path at run time, the compile-time one is the fallback.
#[cfg(all(target_os = "linux", feature = "libarchive"))]
pub(crate) fn comic_child() {
    let path = [
        "NEXTEST_BIN_EXE_fliks-server",
        "NEXTEST_BIN_EXE_fliks_server",
    ]
    .iter()
    .find_map(std::env::var_os)
    .unwrap_or_else(|| env!("CARGO_BIN_EXE_fliks-server").into());
    fliks_server::comics::sandbox::set_exe(std::path::PathBuf::from(path));
}
