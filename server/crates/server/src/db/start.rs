//! `fliks-server db-start`: the private PostgreSQL of an install without Docker (`system.md` rule 60).
use super::role;
use crate::{config::random_hex, jwt_secret::persist};
use sqlx::postgres::{PgConnectOptions, PgPool};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

const ADMIN: &str = "fliks";
const DATABASE: &str = "fliks";
const ADMIN_PASSWORD_FILE: &str = ".db-admin-password";
const APP_PASSWORD_FILE: &str = ".db-password";
const SETTINGS: &str = include_str!("embedded-postgres.conf");
/// Longest crash recovery, or last writes, `pg_ctl` waits for, in seconds.
const WAIT: &str = "300";

pub struct Start {
    /// Holds the cluster (`data`), its log and the two password files.
    pub dir: PathBuf,
    /// Where `initdb` and `pg_ctl` are; `PATH` when unset.
    pub bin_dir: Option<PathBuf>,
    /// Added to the `postgres` command line, so it wins over `postgresql.conf`.
    pub options: String,
    pub port: u16,
}

impl Start {
    pub fn from_env(port: u16) -> Result<Self, BoxError> {
        let text = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        Ok(Self {
            dir: text("FLIKS_PG_DIR")
                .ok_or("set FLIKS_PG_DIR to the folder of the database")?
                .into(),
            bin_dir: text("FLIKS_PG_BIN_DIR").map(Into::into),
            options: text("FLIKS_PG_OPTIONS").unwrap_or_default(),
            port,
        })
    }

    pub async fn run(&self) -> Result<(), BoxError> {
        let data = self.dir.join("data");
        let created = data.join("PG_VERSION").exists();
        if created && !self.dir.join(ADMIN_PASSWORD_FILE).exists() {
            return Err(format!(
                "{} is missing, its database cannot be opened",
                self.dir.join(ADMIN_PASSWORD_FILE).display()
            )
            .into());
        }
        let admin_password = self.secret(ADMIN_PASSWORD_FILE)?;
        let app_password = self.secret(APP_PASSWORD_FILE)?;
        if !created {
            self.init(&data, &admin_password, &app_password).await?;
        }
        if !self.running(&data).await? {
            self.start(&data, "").await?;
        }
        self.prepare(&admin_password, &app_password).await?;
        Ok(())
    }

    /// The database and its role, when missing; gives the login of that role.
    async fn prepare(&self, admin: &str, app: &str) -> Result<PgConnectOptions, BoxError> {
        let db = PgConnectOptions::new_without_pgpass()
            .host("127.0.0.1")
            .port(self.port)
            .database(DATABASE);
        role::create_database(&db, ADMIN, admin).await?;
        let db = db.username(role::DEFAULT_APP_ROLE).password(app);
        role::ensure(&db, app, ADMIN, admin).await?;
        Ok(db)
    }

    fn secret(&self, name: &str) -> Result<String, BoxError> {
        persist(&self.dir, name, &random_hex(32), false)
            .ok_or_else(|| format!("cannot use {}", self.dir.join(name).display()).into())
    }

    /// Made whole beside its final place, written out once, then renamed: a power cut starts it over.
    /// A slow card takes close to a second for each forced write, and there would be hundreds.
    async fn init(&self, data: &Path, admin: &str, app: &str) -> Result<(), BoxError> {
        let fresh = self.dir.join("data.new");
        if fresh.exists() {
            if self.running(&fresh).await? {
                self.stop(&fresh).await?;
            }
            std::fs::remove_dir_all(&fresh)?;
        }
        let logs = self.dir.join("log");
        std::fs::create_dir_all(&logs)?;
        let mut c = self.tool("initdb");
        c.arg("-D")
            .arg(&fresh)
            .args(["-U", ADMIN, "-A", "scram-sha-256", "-E", "UTF8"])
            .args(["--locale=C", "--no-sync"])
            .arg("--pwfile")
            .arg(self.dir.join(ADMIN_PASSWORD_FILE));
        run(c, "initdb").await?;
        let conf = fresh.join("postgresql.conf");
        // Postgres wants forward slashes on Windows too; a quote is doubled inside its strings.
        let logs = logs
            .to_string_lossy()
            .replace('\\', "/")
            .replace('\'', "''");
        let settings = std::fs::read_to_string(&conf)? + &SETTINGS.replace("@LOG_DIR@", &logs);
        std::fs::write(&conf, settings)?;
        self.start(&fresh, "-c fsync=off").await?;
        let filled = self.fill(admin, app).await;
        self.stop(&fresh).await?;
        filled?;
        self.write_out(&fresh).await?;
        std::fs::rename(&fresh, data)?;
        #[cfg(unix)]
        std::fs::File::open(&self.dir)?.sync_all()?;
        tracing::info!("database created in {}", data.display());
        Ok(())
    }

    async fn fill(&self, admin: &str, app: &str) -> Result<(), BoxError> {
        let pool = PgPool::connect_with(self.prepare(admin, app).await?).await?;
        let done = super::migrate(&pool).await;
        pool.close().await;
        Ok(done?)
    }

    /// In one go where the system can (Linux, PostgreSQL 17), else file by file.
    async fn write_out(&self, data: &Path) -> Result<(), BoxError> {
        let sync = || {
            let mut c = self.tool("initdb");
            c.arg("--sync-only").arg("-D").arg(data);
            c
        };
        let mut whole = sync();
        whole.arg("--sync-method=syncfs").stderr(Stdio::null());
        match run(whole, "initdb").await {
            Ok(()) => Ok(()),
            Err(_) => run(sync(), "initdb --sync-only").await,
        }
    }

    async fn stop(&self, data: &Path) -> Result<(), BoxError> {
        let mut c = self.tool("pg_ctl");
        c.arg("-D").arg(data);
        c.args(["-m", "fast", "-w", "-t", WAIT, "stop"]);
        run(c, "pg_ctl stop").await
    }

    async fn running(&self, data: &Path) -> Result<bool, BoxError> {
        let mut c = self.tool("pg_ctl");
        c.arg("-D").arg(data).arg("status");
        let status = c.stdout(Stdio::null()).stderr(Stdio::null()).status();
        Ok(status.await.map_err(|e| format!("pg_ctl: {e}"))?.success())
    }

    async fn start(&self, data: &Path, last: &str) -> Result<(), BoxError> {
        let mut options = format!("-p {}", self.port);
        // Loopback TCP is the only way in, whatever socket folder the build defaults to.
        #[cfg(unix)]
        options.push_str(" -c unix_socket_directories=''");
        // A restore drops and replays every table in one transaction: the default 64 is nearly full.
        options.push_str(" -c max_locks_per_transaction=256");
        options = format!("{options} {} {last}", self.options);
        let log = self.dir.join("log").join("postgres.log");
        let mut c = self.tool("pg_ctl");
        c.arg("-D").arg(data).arg("-l").arg(&log);
        c.args(["-w", "-t", WAIT, "-o", options.trim(), "start"]);
        run(c, "pg_ctl start")
            .await
            .map_err(|e| format!("{e}, see {}", log.display()).into())
    }

    fn tool(&self, name: &str) -> Command {
        let mut c = Command::new(match &self.bin_dir {
            Some(d) => d.join(name),
            None => name.into(),
        });
        c.env("LC_ALL", "C").stdin(Stdio::null());
        c
    }
}

/// Nothing is piped: the database inherits the handles of `pg_ctl` and would hold a pipe open.
async fn run(mut c: Command, what: &str) -> Result<(), BoxError> {
    let status = c
        .stdout(Stdio::null())
        .status()
        .await
        .map_err(|e| format!("{what}: {e}"))?;
    if status.success() {
        return Ok(());
    }
    Err(format!("{what} failed ({status})").into())
}
