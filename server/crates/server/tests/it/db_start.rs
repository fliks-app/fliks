//! `fliks-server db-start` (`docs/spec/system.md` rule 60) with the PostgreSQL programs of this machine.
use crate::fakes::skip;
use fliks_server::db::{role, start::Start};
use sqlx::{ConnectOptions, Connection, postgres::PgConnectOptions};
use std::path::{Path, PathBuf};
use std::process::Command;

/// `FLIKS_TEST_PG_BIN_DIR`, else the newest one Debian and Ubuntu install.
fn bin_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("FLIKS_TEST_PG_BIN_DIR") {
        return Some(d.into());
    }
    let version = |p: &Path| p.file_name()?.to_str()?.parse::<u32>().ok();
    let mut all: Vec<_> = std::fs::read_dir("/usr/lib/postgresql")
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.join("bin/initdb").exists())
        .collect();
    all.sort_by_key(|p| version(p));
    Some(all.pop()?.join("bin"))
}

struct Cluster {
    root: PathBuf,
    start: Start,
}

impl Cluster {
    fn stop(&self) {
        let ok = Command::new(self.start.bin_dir.as_ref().unwrap().join("pg_ctl"))
            .args(["-m", "immediate", "stop", "-D"])
            .arg(self.start.dir.join("data"))
            .status();
        assert!(ok.unwrap().success());
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.start.dir.join(name)).unwrap()
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        if self.start.dir.join("data/postmaster.pid").exists() {
            self.stop();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[tokio::test]
async fn creates_starts_and_reopens_a_private_database() {
    let Some(bin) = bin_dir() else {
        return skip("no PostgreSQL server programs");
    };
    let root = std::env::temp_dir().join(format!("fliks-pg-{}", std::process::id()));
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .unwrap()
        .port();
    let c = Cluster {
        // A space: the path goes through the shell of `pg_ctl` and into postgresql.conf.
        start: Start {
            dir: root.join("a db"),
            bin_dir: Some(bin),
            options: "-c shared_buffers=16MB -c jit=off".into(),
            port,
        },
        root,
    };
    // What a power cut in the middle of the first start leaves.
    std::fs::create_dir_all(c.start.dir.join("data.new/base")).unwrap();
    c.start.run().await.unwrap();
    let (admin, app) = (c.read(".db-admin-password"), c.read(".db-password"));
    assert_ne!(admin, app);
    let opts = PgConnectOptions::new_without_pgpass()
        .host("127.0.0.1")
        .port(port)
        .database("fliks")
        .username(role::DEFAULT_APP_ROLE);
    assert!(opts.clone().password("wrong").connect().await.is_err());
    let opts = opts.password(&app);
    let mut db = opts.connect().await.unwrap();
    assert!(role::status(&mut db).await.unwrap().ready());
    let buffers: String = sqlx::query_scalar("SHOW shared_buffers")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(buffers, "16MB", "the options win over the file");
    let locks: String = sqlx::query_scalar("SHOW max_locks_per_transaction")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(locks, "256", "a restore fits in one transaction");
    sqlx::query("CREATE TABLE kept (id int)")
        .execute(&mut db)
        .await
        .unwrap();
    let forced: String = sqlx::query_scalar("SHOW fsync")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(forced, "on", "only the making of a database does without");
    let migrated: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert!(migrated > 0, "a new database comes with its tables");
    assert!(!c.start.dir.join("data.new").exists());
    db.close().await.unwrap();

    c.start.run().await.unwrap();
    c.stop();
    c.start.run().await.unwrap();
    assert_eq!(app, c.read(".db-password"));
    let mut db = opts.connect().await.unwrap();
    sqlx::query("SELECT * FROM kept")
        .execute(&mut db)
        .await
        .unwrap();
    db.close().await.unwrap();

    std::fs::remove_file(c.start.dir.join(".db-admin-password")).unwrap();
    let e = c.start.run().await.unwrap_err().to_string();
    assert!(e.contains(".db-admin-password is missing"), "{e}");
    assert!(!c.start.dir.join(".db-admin-password").exists());
}
