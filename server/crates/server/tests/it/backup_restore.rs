//! Backup and restore through the real router on a scratch database (`docs/spec/system.md`, Vectors).
//! Skipped locally without `DATABASE_URL`, `pg_dump` or `psql` (a failure under CI); refuses to touch a database named `fliks`.
use crate::{fakes::skip, session};
use axum::{Router, body::Body, http::Request};
use fliks_server::system::Shared;
use fliks_server::{app, config::Config, db, state::AppState};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, PgPool, postgres::PgPoolOptions};
use std::{
    collections::HashMap, os::unix::fs::PermissionsExt, path::PathBuf, process::Command, sync::Arc,
};
use tower::ServiceExt;

const SECRET: &str = "0123456789abcdef0123456789abcdef";

/// `postgres://user:pass@host:port/db` into the `DB_*` variables.
fn db_env(url: &str, name: &str) -> HashMap<String, String> {
    let rest = url.strip_prefix("postgres://").expect("postgres url");
    let (auth, host) = rest.split_once('@').expect("credentials");
    let (user, pass) = auth.split_once(':').unwrap_or((auth, ""));
    let (hostport, _) = host.split_once('/').unwrap_or((host, ""));
    let (h, p) = hostport.split_once(':').unwrap_or((hostport, "5432"));
    [
        ("DB_HOST", h),
        ("DB_PORT", p),
        ("DB_USERNAME", user),
        ("DB_PASSWORD", pass),
        ("DB_NAME", name),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect()
}

/// A plain-SQL dump of `name` as earlier builds wrote them.
fn plain_dump(url: &str, name: &str) -> String {
    let env = db_env(url, name);
    let out = Command::new("pg_dump")
        .args([
            "-h",
            &env["DB_HOST"],
            "-p",
            &env["DB_PORT"],
            "-U",
            &env["DB_USERNAME"],
        ])
        .args([
            "-d",
            name,
            "--clean",
            "--if-exists",
            "--no-owner",
            "--no-privileges",
        ])
        .env("PGPASSWORD", &env["DB_PASSWORD"])
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
}

struct Scratch {
    url: String,
    name: String,
    pool: PgPool,
}

impl Scratch {
    async fn create(url: &str, migrate: Option<usize>) -> Self {
        let name = format!("s5sys_{}", fliks_server::config::random_hex(6));
        assert_ne!(name, "fliks");
        let admin = url.rsplit_once('/').unwrap().0.to_owned() + "/postgres";
        let mut c = PgConnection::connect(&admin).await.unwrap();
        // template1 is migrated: a partial migration needs an empty start.
        let template = if migrate.is_some() {
            " TEMPLATE template0"
        } else {
            ""
        };
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE {name}{template}"
        )))
        .execute(&mut c)
        .await
        .unwrap();
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect(&format!("{}/{name}", url.rsplit_once('/').unwrap().0))
            .await
            .unwrap();
        match migrate {
            None => db::migrate(&pool).await.unwrap(),
            Some(n) => {
                let mut m = sqlx::migrate!("../../migrations");
                m.migrations = std::borrow::Cow::Owned(m.migrations[..n].to_vec());
                m.run(&pool).await.unwrap();
            }
        }
        Self {
            url: url.into(),
            name,
            pool,
        }
    }

    async fn drop_db(self) {
        self.pool.close().await;
        let admin = self.url.rsplit_once('/').unwrap().0.to_owned() + "/postgres";
        let mut c = PgConnection::connect(&admin).await.unwrap();
        let sql = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name);
        // An autovacuum worker on the fresh database is not the app role's to terminate: it leaves in moments.
        for _ in 0..40 {
            match sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .execute(&mut c)
                .await
            {
                Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("42501") => {
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
                r => return r.map(drop).unwrap(),
            }
        }
        panic!("{} could not be dropped", self.name);
    }
}

/// The same callers, backing up `old`: a database from before the sessions table cannot
/// authenticate anyone, so requests are served against `c`'s database with the env of `old`.
fn backing_up(c: &Ctx, old: &Scratch, url: &str) -> Ctx {
    let env = db_env(url, &old.name);
    let mut st = AppState::new(
        c.st.db.clone(),
        Config::from_lookup(|k| env.get(k).cloned()),
        SECRET,
    );
    st.system = Arc::new(Shared::supervised_by(None));
    Ctx {
        app: app::router(st.clone(), None, "/nonexistent".into(), None),
        st,
        limited: c.limited.clone(),
        admin: c.admin.clone(),
        dir: c.dir.clone(),
    }
}

struct Ctx {
    app: Router,
    st: AppState,
    admin: String,
    limited: String,
    dir: PathBuf,
}

async fn ctx(s: &Scratch, url: &str) -> Ctx {
    let env = db_env(url, &s.name);
    let mut st = AppState::new(
        s.pool.clone(),
        Config::from_lookup(|k| env.get(k).cloned()),
        SECRET,
    );
    // The test process must not restart itself after a restore, whatever supervises the runner.
    st.system = Arc::new(Shared::supervised_by(None));
    sqlx::query(
        r#"INSERT INTO roles (name, permissions) VALUES ('limited', '["settings.access"]')"#,
    )
    .execute(&s.pool)
    .await
    .unwrap();
    let mut toks = vec![];
    for (name, admin) in [("admin", true), ("limited", false)] {
        let id: i32 = sqlx::query_scalar(
            r#"INSERT INTO users (username, "isAdmin", "roleId") VALUES ($1, $2, (SELECT id FROM roles WHERE name = 'limited' AND NOT $2)) RETURNING id"#,
        )
        .bind(name)
        .bind(admin)
        .fetch_one(&s.pool)
        .await
        .unwrap();
        toks.push(session::token(&st, id, name).await);
    }
    fliks_server::tasks::spawn(&st);
    Ctx {
        app: app::router(st.clone(), None, "/nonexistent".into(), None),
        st,
        limited: toks.pop().unwrap(),
        admin: toks.pop().unwrap(),
        dir: fliks_server::system::backup::dir(),
    }
}

async fn call(
    c: &Ctx,
    method: &str,
    uri: &str,
    tok: &str,
    body: Value,
) -> (u16, axum::http::HeaderMap, Vec<u8>) {
    call_with(c, method, uri, tok, body, &[]).await
}

async fn call_with(
    c: &Ctx,
    method: &str,
    uri: &str,
    tok: &str,
    body: Value,
    headers: &[(&str, &str)],
) -> (u16, axum::http::HeaderMap, Vec<u8>) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {tok}"))
        .header("content-type", "application/json");
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let res = c
        .app
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let (status, h) = (res.status().as_u16(), res.headers().clone());
    (
        status,
        h,
        axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
}

fn json_of(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap_or(Value::Null)
}

async fn setting(pool: &PgPool, key: &str) -> Option<String> {
    sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
        .bind(key)
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn backup_and_restore_on_a_scratch_database() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return skip("DATABASE_URL unset");
    };
    if !have("pg_dump") || !have("psql") || !have("pg_restore") {
        return skip("pg_dump, psql or pg_restore missing");
    }
    let _ = std::fs::remove_dir_all(fliks_server::system::backup::dir());
    let scratch = Scratch::create(&url, None).await;
    let old = Scratch::create(
        &url,
        Some(sqlx::migrate!("../../migrations").migrations.len() - 1),
    )
    .await;
    let (c, c_old) = {
        let c = ctx(&scratch, &url).await;
        let c_old = backing_up(&c, &old, &url);
        (c, c_old)
    };
    let role = format!("plugin_s5sys_{}", fliks_server::config::random_hex(4));
    let body = tokio::spawn({
        let (url, role) = (url.clone(), role.clone());
        async move {
            run(
                &c,
                &c_old,
                &scratch.pool,
                &old.pool,
                &role,
                (&url, &scratch.name),
            )
            .await;
            (scratch, old, url)
        }
    })
    .await;
    let _ = std::fs::remove_dir_all(fliks_server::system::backup::dir());
    let (scratch, old, url) = match body {
        Ok(t) => t,
        Err(e) => {
            // The scratch databases are only dropped once the body is known; a panic leaves them for inspection.
            std::panic::resume_unwind(e.into_panic());
        }
    };
    scratch.drop_db().await;
    old.drop_db().await;
    let mut admin =
        PgConnection::connect(&(url.rsplit_once('/').unwrap().0.to_owned() + "/postgres"))
            .await
            .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP ROLE IF EXISTS {role}")))
        .execute(&mut admin)
        .await
        .unwrap();
}

async fn run(c: &Ctx, c_old: &Ctx, pool: &PgPool, old_pool: &PgPool, role: &str, db: (&str, &str)) {
    // settings.access alone is not enough, and nothing exists yet.
    assert_eq!(
        call(c, "GET", "/api/system/backups", &c.limited, Value::Null)
            .await
            .0,
        403
    );
    assert_eq!(
        call(c, "POST", "/api/system/backup", &c.limited, Value::Null)
            .await
            .0,
        403
    );
    let (s, _, b) = call(c, "GET", "/api/system/backups", &c.admin, Value::Null).await;
    assert_eq!((s, json_of(&b)), (200, json!([])));

    // create: name pattern, size, content, modes
    sqlx::query("INSERT INTO app_settings (key, value) VALUES ('s5_marker', 'before')")
        .execute(pool)
        .await
        .unwrap();
    let (s, _, b) = call(c, "POST", "/api/system/backup", &c.admin, Value::Null).await;
    assert_eq!(s, 201, "{}", String::from_utf8_lossy(&b));
    let made = json_of(&b);
    let name = made["filename"].as_str().unwrap().to_owned();
    assert!(
        name.starts_with("fliks-backup-")
            && name.ends_with("Z.dump")
            && !name[..name.len() - 5].contains([':', '.'])
    );
    let file = c.dir.join(&name);
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(made["size"].as_u64().unwrap(), bytes.len() as u64);
    assert!(bytes.starts_with(b"PGDMP"));
    assert!(made.get("pluginsSkipped").is_none());
    let text = plain_dump(db.0, db.1);
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        std::fs::metadata(&c.dir).unwrap().permissions().mode() & 0o777,
        0o700
    );

    // download: bytes, headers, range
    let (s, h, bytes) = call(
        c,
        "GET",
        &format!("/api/system/backups/{name}"),
        &c.admin,
        Value::Null,
    )
    .await;
    assert_eq!(
        (s, bytes.as_slice()),
        (200, std::fs::read(&file).unwrap().as_slice())
    );
    assert_eq!(h["content-type"], "application/octet-stream");
    assert_eq!(
        h["content-disposition"],
        format!("attachment; filename=\"{name}\"")
    );
    assert!(h["etag"].to_str().unwrap().starts_with("W/\""));
    let (s, _, part) = call_with(
        c,
        "GET",
        &format!("/api/system/backups/{name}"),
        &c.admin,
        Value::Null,
        &[("range", "bytes=0-9")],
    )
    .await;
    assert_eq!((s, part.as_slice()), (206, &bytes[..10]));
    assert_eq!(
        call(
            c,
            "GET",
            "/api/system/backups/a%2Fb.sql",
            &c.admin,
            Value::Null
        )
        .await
        .0,
        400
    );
    assert_eq!(
        call(
            c,
            "GET",
            "/api/system/backups/missing.sql",
            &c.admin,
            Value::Null
        )
        .await
        .0,
        404
    );

    // list order: newest first, ties by name descending
    let other = c.dir.join("aaa-older.sql");
    std::fs::write(&other, "-- x").unwrap();
    let stamp = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::fs::File::options()
        .write(true)
        .open(&other)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    let (_, _, b) = call(c, "GET", "/api/system/backups", &c.admin, Value::Null).await;
    let names: Vec<String> = json_of(&b)
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["filename"].as_str().unwrap().into())
        .collect();
    assert_eq!(names, [name.clone(), "aaa-older.sql".into()]);
    std::fs::remove_file(&other).unwrap();

    // round trip
    sqlx::query("DELETE FROM app_settings WHERE key = 's5_marker'")
        .execute(pool)
        .await
        .unwrap();
    let (s, _, b) = call(
        c,
        "POST",
        "/api/system/restore",
        &c.admin,
        json!({"filename": name}),
    )
    .await;
    if fliks_server::db::server_version(pool).await.unwrap() < 170_000 {
        // Every restore below is refused there: a_server_before_17_refuses_a_restore_untouched.
        assert_eq!(
            (s, json_of(&b)["key"].clone()),
            (400, json!("system.restore_needs_pg17"))
        );
        return;
    }
    assert_eq!(
        (s, json_of(&b)),
        (201, json!({"pluginsNotRestored": [], "restarting": false}))
    );
    assert_eq!(setting(pool, "s5_marker").await.as_deref(), Some("before"));

    // bad bodies and names
    for (body, want) in [
        (json!({}), "undefined"),
        (json!({"filename": ["a.sql"]}), "a.sql"),
        (json!({"filename": 7}), "7"),
        (json!({"filename": "../x.sql"}), "../x.sql"),
    ] {
        let (s, _, b) = call(c, "POST", "/api/system/restore", &c.admin, body).await;
        assert_eq!(
            (s, json_of(&b)["message"].clone()),
            (400, json!(format!("Invalid backup name \"{want}\"")))
        );
    }
    assert_eq!(
        call(
            c,
            "POST",
            "/api/system/restore",
            &c.admin,
            json!({"filename": "nope.sql"})
        )
        .await
        .0,
        404
    );
    assert_eq!(
        call(
            c,
            "POST",
            "/api/system/restore",
            &c.limited,
            json!({"filename": name})
        )
        .await
        .0,
        403
    );

    // a dump cut short, as earlier builds could leave one: refused before anything is replaced
    let cut = c.dir.join("cut.sql");
    let whole = plain_dump(db.0, db.1);
    let half: Vec<&str> = whole.lines().take(whole.lines().count() / 2).collect();
    std::fs::write(&cut, half.join("\n")).unwrap();
    let (s, _, b) = call(
        c,
        "POST",
        "/api/system/restore",
        &c.admin,
        json!({"filename": "cut.sql"}),
    )
    .await;
    assert_eq!(s, 400, "{}", json_of(&b));
    // the same cut in an archive is refused too, not a server fault
    let whole = std::fs::read(&file).unwrap();
    std::fs::write(c.dir.join("cut.dump"), &whole[..whole.len() / 2]).unwrap();
    let (s, _, b) = call(
        c,
        "POST",
        "/api/system/restore",
        &c.admin,
        json!({"filename": "cut.dump"}),
    )
    .await;
    assert_eq!(
        (s, json_of(&b)["key"].clone()),
        (400, json!("system.restore_damaged"))
    );
    // corrupt dump: 500 with the tool's last line, database unchanged (single transaction)
    let corrupt = c.dir.join("corrupt.sql");
    let shell = "COPY public._sqlx_migrations (version) FROM stdin;\n1789000001590\n\\.\n\
                 -- PostgreSQL database dump complete\n";
    std::fs::write(&corrupt, format!("SELECT 1/0;\n{shell}")).unwrap();
    let (s, _, b) = call(
        c,
        "POST",
        "/api/system/restore",
        &c.admin,
        json!({"filename": "corrupt.sql"}),
    )
    .await;
    assert_eq!(s, 500);
    assert!(
        json_of(&b)["message"]
            .as_str()
            .unwrap()
            .contains("division by zero"),
        "{}",
        String::from_utf8_lossy(&b)
    );
    assert_eq!(setting(pool, "s5_marker").await.as_deref(), Some("before"));

    // meta-commands refused, \restrict accepted
    std::fs::write(&corrupt, "\\! touch /tmp/fliks-s5-pwned\n").unwrap();
    let (s, _, b) = call(
        c,
        "POST",
        "/api/system/restore",
        &c.admin,
        json!({"filename": "corrupt.sql"}),
    )
    .await;
    assert_eq!(
        (s, json_of(&b)["message"].clone()),
        (400, json!("Backup contains psql meta-commands"))
    );
    assert!(!std::path::Path::new("/tmp/fliks-s5-pwned").exists());
    std::fs::write(
        &corrupt,
        format!("{text}\\restrict k3y\n\\unrestrict k3y\n"),
    )
    .unwrap();
    assert_eq!(
        call(
            c,
            "POST",
            "/api/system/restore",
            &c.admin,
            json!({"filename": "corrupt.sql"})
        )
        .await
        .0,
        201
    );

    // a plain dump holding plugin data is refused (rule 23), and no role is made
    std::fs::write(
        &corrupt,
        format!("{text}GRANT SELECT ON public.app_settings TO {role};\n"),
    )
    .unwrap();
    let (s, _, b) = call(
        c,
        "POST",
        "/api/system/restore",
        &c.admin,
        json!({"filename": "corrupt.sql"}),
    )
    .await;
    assert_eq!(s, 409, "{}", String::from_utf8_lossy(&b));
    assert!(
        json_of(&b)["message"]
            .as_str()
            .unwrap()
            .starts_with("BACKUP_HAS_PLUGIN_DATA")
    );
    let kept: bool = sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_roles WHERE rolname = $1)")
        .bind(role)
        .fetch_one(pool)
        .await
        .unwrap();
    assert!(!kept);

    // 409 while a command runs; idle restore leaves no running row, and sweeps the dump's own
    let external = |kind: &'static str| {
        sqlx::query(
            r#"INSERT INTO tasks (id, "rootId", position, kind, lane, state, "originKind")
               SELECT i, i, i, $1, $1, 'running', 'manual' FROM (SELECT nextval('tasks_id_seq') AS i) n"#,
        )
        .bind(kind)
        .execute(pool)
    };
    external("RescanAll").await.unwrap();
    let (s, _, b) = call(
        c,
        "POST",
        "/api/system/restore",
        &c.admin,
        json!({"filename": name}),
    )
    .await;
    assert_eq!(
        (s, json_of(&b)["message"].clone()),
        (409, json!("A command is running"))
    );
    sqlx::query("UPDATE tasks SET state = 'done'")
        .execute(pool)
        .await
        .unwrap();
    external("RescanMissingFiles").await.unwrap();
    let (s, _, b) = call(c, "POST", "/api/system/backup", &c.admin, Value::Null).await;
    assert_eq!(s, 201);
    let with_running = json_of(&b)["filename"].as_str().unwrap().to_owned();
    sqlx::query("DELETE FROM tasks")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(
        call(
            c,
            "POST",
            "/api/system/restore",
            &c.admin,
            json!({"filename": with_running})
        )
        .await
        .0,
        201
    );
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT kind, state FROM tasks WHERE kind IN ('RescanAll', 'RescanMissingFiles') ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            ("RescanAll".to_owned(), "done".to_owned()),
            ("RescanMissingFiles".to_owned(), "failed".to_owned())
        ]
    );

    // A dump from one migration back restores into today's database, at today's schema
    sqlx::query(r#"INSERT INTO users (id, username, "isAdmin") VALUES (1, 'admin', true)"#)
        .execute(old_pool)
        .await
        .unwrap();
    let old_name = fliks_server::system::backup::create(&c_old.st.cfg, old_pool, &c_old.dir)
        .await
        .unwrap()
        .filename;
    let total = sqlx::migrate!("../../migrations").migrations.len() as i64;
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(old_pool)
        .await
        .unwrap();
    assert_eq!(before, total - 1);
    // the current database holds objects the old dump lacks (a plugin schema, the newest migration's)
    sqlx::query("CREATE SCHEMA plugin_s5sys_stale")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("CREATE TABLE plugin_s5sys_stale.t (a int)")
        .execute(pool)
        .await
        .unwrap();
    let (s, _, b) = call(
        c,
        "POST",
        "/api/system/restore",
        &c.admin,
        json!({"filename": old_name}),
    )
    .await;
    assert_eq!(s, 201, "{}", String::from_utf8_lossy(&b));
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(after, total);
    let stale: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM pg_namespace WHERE nspname = 'plugin_s5sys_stale')",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(!stale);

    // The restore replaced every row, sessions included: the dump predates them, so everyone is signed out
    let (s, _, _) = call(c, "GET", "/api/system/backups", &c.admin, Value::Null).await;
    assert_eq!(s, 401);
    let sid = session::new(&c.st, 1).await;
    let admin = c.st.jwt.sign_access(1, "admin", sid).unwrap().token;

    // delete: 200, then 404
    let (s, _, b) = call(
        c,
        "DELETE",
        &format!("/api/system/backups/{name}"),
        &admin,
        Value::Null,
    )
    .await;
    assert_eq!((s, json_of(&b)), (200, json!({"ok": true})));
    assert_eq!(
        call(
            c,
            "DELETE",
            &format!("/api/system/backups/{name}"),
            &admin,
            Value::Null
        )
        .await
        .0,
        404
    );
}

fn pre_files(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn cfg_for(url: &str, name: &str) -> Config {
    let env = db_env(url, name);
    Config::from_lookup(|k| env.get(k).cloned())
}

async fn pre_backup(
    url: &str,
    db: &str,
    pool: &PgPool,
    dir: &std::path::Path,
) -> Result<(), String> {
    let pending = fliks_server::db::pending_version(pool)
        .await
        .map_err(|e| e.to_string())?;
    fliks_server::system::backup::before_migration_in(&cfg_for(url, db), pool, dir, pending)
        .await
        .map_err(|e| e.to_string())
}

#[tokio::test]
async fn pre_migration_backup_on_scratch_databases() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return skip("DATABASE_URL unset");
    };
    if !have("pg_dump") {
        return skip("pg_dump missing");
    }
    let total = sqlx::migrate!("../../migrations").migrations.len();
    let dir = PathBuf::from(format!(
        "/tmp/fliks-parity/pre-migration-{}",
        fliks_server::config::random_hex(6)
    ));

    let behind = Scratch::create(&url, Some(total - 1)).await;
    pre_backup(&url, &behind.name, &behind.pool, &dir)
        .await
        .unwrap();
    let files = pre_files(&dir);
    assert_eq!(files.len(), 1);
    assert!(files[0].starts_with("fliks-pre-migration-v") && files[0].ends_with(".dump"));
    assert!(
        std::fs::read(dir.join(&files[0]))
            .unwrap()
            .starts_with(b"PGDMP")
    );

    // A failing dump (unknown database) refuses to migrate.
    let err = pre_backup(&url, "no_such_db", &behind.pool, &dir)
        .await
        .unwrap_err();
    assert!(err.contains("migrations not applied"), "{err}");
    assert_eq!(pre_files(&dir).len(), 1);
    behind.drop_db().await;

    // A crash loop keeps the newest 3 and the oldest dump of the version.
    let oldest = files[0].clone();
    for _ in 0..4 {
        let s = Scratch::create(&url, Some(total - 1)).await;
        pre_backup(&url, &s.name, &s.pool, &dir).await.unwrap();
        s.drop_db().await;
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let kept = pre_files(&dir);
    assert_eq!(kept.len(), 4);
    assert!(kept.contains(&oldest), "{kept:?}");

    // Up to date and empty databases dump nothing.
    let before = pre_files(&dir);
    let current = Scratch::create(&url, None).await;
    pre_backup(&url, &current.name, &current.pool, &dir)
        .await
        .unwrap();
    current.drop_db().await;
    let fresh = Scratch::create(&url, Some(0)).await;
    sqlx::query("DROP TABLE _sqlx_migrations")
        .execute(&fresh.pool)
        .await
        .unwrap();
    pre_backup(&url, &fresh.name, &fresh.pool, &dir)
        .await
        .unwrap();
    fresh.drop_db().await;
    assert_eq!(pre_files(&dir), before);
    let _ = std::fs::remove_dir_all(&dir);
}
