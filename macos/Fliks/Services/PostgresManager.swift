import Foundation
import os
import Security

/// Manages the embedded PostgreSQL 18 lifecycle: init, start, stop,
/// health checks, and database creation.
///
/// All pg binaries need `DYLD_LIBRARY_PATH` pointing at the bundled
/// `postgres/lib/` so they can find libpq, libpgtypes, etc.
actor PostgresManager {

    private let logger = Logger(subsystem: "app.fliks.macos", category: "Postgres")

    private let binDir: URL
    private let libDir: URL
    private let shareDir: URL
    private let dataDir: URL
    private let logFile: URL
    private let port: UInt16

    /// Password of the `fliks` superuser, kept in the tray-private `Paths.dbAdminPasswordFile`.
    private var password = ""
    private var passwordUnsaved = false
    /// Password of the `fliks_app` role the server connects with (`Paths.dbPasswordFile`), set by `provisionAppRole`.
    private(set) var dbPassword = ""

    private var hbaFile: URL { dataDir.appendingPathComponent("pg_hba.conf") }

    /// Common environment variables injected into every pg command.
    /// Includes Homebrew lib dirs for transitive dependencies (libintl, libicu, etc.).
    private var pgEnv: [String: String] {
        let brewLib = "/opt/homebrew/lib"
        var env = [
            "DYLD_LIBRARY_PATH": "\(libDir.path):\(brewLib)",
            "DYLD_FALLBACK_LIBRARY_PATH": "\(libDir.path):\(brewLib)",
            "LC_ALL": "C",
        ]
        if !password.isEmpty { env["PGPASSWORD"] = password }
        return env
    }

    init(port: UInt16 = 5433) {
        self.binDir   = Paths.pgBinDir
        self.libDir   = Paths.pgLibDir
        self.shareDir = Paths.pgShareDir
        self.dataDir  = Paths.pgDataDir
        self.logFile  = Paths.pgLogFile
        self.port     = port
    }

    // MARK: - Public API

    /// First-launch initialization: runs `initdb` if the data directory
    /// doesn't contain a `PG_VERSION` file yet.
    func initialize() async throws {
        let pgVersion = dataDir.appendingPathComponent("PG_VERSION")
        let clusterExists = FileManager.default.fileExists(atPath: pgVersion.path)
        try loadPassword(clusterExists: clusterExists)
        guard !clusterExists else {
            logger.info("PostgreSQL data directory already initialized")
            // A cluster already on scram lost its admin password file: only single-user mode can reset it.
            if passwordUnsaved && !hbaTrusts() {
                try await resetPasswordSingleUser()
                try savePassword()
            }
            return
        }

        logger.info("Running initdb...")
        try Paths.ensureDirectory(dataDir)

        // Set data dir permissions to 0700 (required by initdb).
        try FileManager.default.setAttributes(
            [.posixPermissions: 0o700],
            ofItemAtPath: dataDir.path
        )

        var env = pgEnv
        env["PGDATA"] = dataDir.path

        // initdb reads the role password from the file.
        try savePassword()
        let result = try await ProcessRunner.run(
            executable: binDir.appendingPathComponent("initdb"),
            arguments: [
                "-D", dataDir.path,
                "--auth=scram-sha-256",
                "--pwfile=\(Paths.dbAdminPasswordFile.path)",
                "--username=fliks",
                "--encoding=UTF-8",
                "--locale=C",
                "--pgdata=\(dataDir.path)",
            ],
            environment: env,
            timeout: 60
        )

        guard result.succeeded else {
            throw PostgresError.initFailed(result.stderr)
        }

        // Tune postgresql.conf for embedded usage.
        try tweakConfig()
        try writeHba()
        logger.info("PostgreSQL initialized successfully")
    }

    /// Start the PostgreSQL server and wait until it accepts connections.
    func start() async throws {
        if await isPostmasterRunning() {
            // A force-quit app leaves its postmaster running.
            logger.info("PostgreSQL is already running")
        } else {
            try await startPostmaster()
        }

        try await waitForReady()
        // A postmaster that outlived the app may still trust connections in memory
        // while pg_hba.conf already says scram.
        try await reload()
        if hbaTrusts() { try await migrateToScram() }
        logger.info("PostgreSQL is ready")
    }

    /// Create the `fliks` database if it doesn't exist yet, then hand it to the `fliks_app` role.
    func createDatabaseIfNeeded() async throws {
        logger.info("Ensuring 'fliks' database exists...")

        // Check if database exists first to avoid ERROR log on restarts.
        let check = try await ProcessRunner.run(
            executable: binDir.appendingPathComponent("psql"),
            arguments: [
                "-w", "-h", "localhost",
                "-p", String(port),
                "-U", "fliks",
                "-d", "postgres",
                "-tAc", "SELECT 1 FROM pg_database WHERE datname = 'fliks'",
            ],
            environment: pgEnv,
            timeout: 10
        )

        guard check.succeeded else { throw PostgresError.createDBFailed(check.stderr) }

        if check.stdout.trimmingCharacters(in: .whitespacesAndNewlines) != "1" {
            let result = try await ProcessRunner.run(
                executable: binDir.appendingPathComponent("createdb"),
                arguments: [
                    "-w", "-h", "localhost",
                    "-p", String(port),
                    "-U", "fliks",
                    "fliks",
                ],
                environment: pgEnv,
                timeout: 10
            )

            if !result.succeeded {
                throw PostgresError.createDBFailed(result.stderr)
            }
        }

        try await provisionAppRole()
    }

    /// Gracefully stop PostgreSQL.
    func stop() async throws {
        logger.info("Stopping PostgreSQL...")

        let result = try await ProcessRunner.run(
            executable: binDir.appendingPathComponent("pg_ctl"),
            arguments: ["-D", dataDir.path, "-m", "fast", "-t", "60", "stop"],
            environment: pgEnv,
            timeout: 65
        )

        if !result.succeeded {
            logger.warning("pg_ctl stop failed: \(result.stderr)")
        }
    }

    /// Whether the postmaster is gone. A connection probe can't tell that from a busy disk, which delays
    /// every answer for seconds; `pg_ctl status` exits 3 only when the process no longer exists.
    func hasStopped() async -> Bool {
        await postmasterStatus() == 3
    }

    /// Check if PostgreSQL is currently accepting connections.
    func isReady() async -> Bool {
        guard let result = try? await ProcessRunner.run(
            executable: binDir.appendingPathComponent("pg_isready"),
            arguments: ["-h", "localhost", "-p", String(port), "-U", "fliks"],
            environment: pgEnv,
            timeout: 5
        ) else {
            return false
        }
        return result.succeeded
    }

    // MARK: - Private

    private func startPostmaster() async throws {
        logger.info("Starting PostgreSQL on port \(self.port)...")

        let result = try await ProcessRunner.run(
            executable: binDir.appendingPathComponent("pg_ctl"),
            arguments: [
                // No wait: `waitForReady` does it, and stays cancellable through a long crash recovery.
                "-W",
                "-D", dataDir.path,
                "-l", logFile.path,
                // postgres word-splits -o: the path is single-quoted, and the empty unix_socket_directories turns the socket off.
                "-o", "-p \(port) -c dynamic_library_path='\(libDir.appendingPathComponent("postgresql").path)' -c unix_socket_directories=''",
                "start",
            ],
            environment: pgEnv,
            timeout: 30
        )

        guard result.succeeded else {
            throw PostgresError.startFailed(result.stderr)
        }
    }

    private func isPostmasterRunning() async -> Bool {
        await postmasterStatus() == 0
    }

    /// Exit code of `pg_ctl status`, nil when it could not run.
    private func postmasterStatus() async -> Int32? {
        let result = try? await ProcessRunner.run(
            executable: binDir.appendingPathComponent("pg_ctl"),
            arguments: ["-D", dataDir.path, "status"],
            environment: pgEnv,
            timeout: 10
        )
        return result?.exitCode
    }

    private func reload() async throws {
        let result = try await ProcessRunner.run(
            executable: binDir.appendingPathComponent("pg_ctl"),
            arguments: ["-D", dataDir.path, "reload"],
            environment: pgEnv,
            timeout: 10
        )
        guard result.succeeded else { throw PostgresError.startFailed("pg_ctl reload: \(result.stderr)") }
    }

    /// Read the admin password file, or generate a password in memory (64 hex characters): the file is
    /// written by `savePassword` once the role has it, so a failed reset is retried at the next launch.
    private func loadPassword(clusterExists: Bool) throws {
        if let stored = Self.readPassword(Paths.dbAdminPasswordFile) {
            password = stored
            passwordUnsaved = false
            return
        }

        // A cluster from before the app role: `.db-password` still holds the superuser password.
        if clusterExists,
           !FileManager.default.fileExists(atPath: Paths.dbPasswordNextFile.path),
           let legacy = Self.readPassword(Paths.dbPasswordFile) {
            try writeSecret(legacy, to: Paths.dbAdminPasswordFile)
            password = legacy
            passwordUnsaved = false
            return
        }

        password = try Self.randomPassword()
        passwordUnsaved = true
    }

    /// Writes the admin password file when `loadPassword` generated it.
    private func savePassword() throws {
        guard passwordUnsaved else { return }
        try writeSecret(password, to: Paths.dbAdminPasswordFile)
        passwordUnsaved = false
    }

    /// Temp file + rename, mode 0600.
    private func writeSecret(_ value: String, to file: URL) throws {
        try Paths.ensureDirectory(file.deletingLastPathComponent())
        let temp = file.path + ".tmp"
        let fd = open(temp, O_WRONLY | O_CREAT | O_TRUNC, 0o600)
        guard fd >= 0 else { throw PostgresError.initFailed("cannot write \(file.path)") }
        let written = write(fd, value, value.utf8.count)
        close(fd)
        guard written == value.utf8.count, rename(temp, file.path) == 0 else {
            throw PostgresError.initFailed("cannot write \(file.path)")
        }
    }

    private static func readPassword(_ file: URL) -> String? {
        guard let text = try? String(contentsOf: file, encoding: .utf8) else { return nil }
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.range(of: "^[0-9a-f]{64}$", options: .regularExpression) == nil ? nil : trimmed
    }

    private static func randomPassword() throws -> String {
        var bytes = [UInt8](repeating: 0, count: 32)
        guard SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess else {
            throw PostgresError.initFailed("no random bytes for the database password")
        }
        return bytes.map { String(format: "%02x", $0) }.joined()
    }

    /// Runs the bundled `fliks-server db-role` so the server connects as `fliks_app`, never as the superuser.
    /// `.db-password` is replaced only by the final rename of `.db-password.next`, so a crash redoes the steps.
    private func provisionAppRole() async throws {
        guard let server = Paths.serverBinary else { throw PostgresError.roleFailed("fliks-server is missing from the app bundle") }

        let next = Paths.dbPasswordNextFile
        let candidate: String
        var pendingRename = true
        if let pending = Self.readPassword(next) {
            candidate = pending
        } else if let current = Self.readPassword(Paths.dbPasswordFile), current != password {
            candidate = current
            pendingRename = false
        } else {
            candidate = try Self.randomPassword()
            try writeSecret(candidate, to: next)
        }

        let result = try await ProcessRunner.run(
            executable: server,
            arguments: ["db-role"],
            environment: [
                "DB_HOST": "localhost",
                "DB_PORT": String(port),
                "DB_NAME": "fliks",
                "DB_USERNAME": "fliks_app",
                "DB_PASSWORD": candidate,
                "DB_ADMIN_USERNAME": "fliks",
                "DB_ADMIN_PASSWORD": password,
            ],
            timeout: 90
        )
        guard result.succeeded else { throw PostgresError.roleFailed(result.stderr) }

        if pendingRename, rename(next.path, Paths.dbPasswordFile.path) != 0 {
            throw PostgresError.roleFailed("cannot replace \(Paths.dbPasswordFile.path)")
        }
        dbPassword = candidate
    }

    /// Whether any line of `pg_hba.conf` still uses the `trust` method.
    private func hbaTrusts() -> Bool {
        guard let hba = try? String(contentsOf: hbaFile, encoding: .utf8) else { return false }
        return hba.split(separator: "\n").contains { line in
            let body = line.split(separator: "#", maxSplits: 1, omittingEmptySubsequences: false).first ?? ""
            return body.split(whereSeparator: \.isWhitespace).contains("trust")
        }
    }

    /// TCP loopback only, scram everywhere: the same file a fresh cluster ends up with.
    private func writeHba() throws {
        let hba = """
        # TYPE  DATABASE  USER  ADDRESS       METHOD
        host    all       all   127.0.0.1/32  scram-sha-256
        host    all       all   ::1/128       scram-sha-256

        """
        try hba.write(to: hbaFile, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: hbaFile.path)
    }

    /// Live repair of a trust cluster: set the role password while trust still lets us in,
    /// then close `pg_hba.conf`. A crash in between leaves `trust`, so the next launch retries.
    private func migrateToScram() async throws {
        logger.info("Switching the PostgreSQL cluster from trust to scram-sha-256")
        // The statement goes through stdin: argv is visible in `ps`, and the output is
        // not logged because an error echoes the statement.
        let result = try await ProcessRunner.run(
            executable: binDir.appendingPathComponent("psql"),
            arguments: ["-w", "-h", "localhost", "-p", String(port), "-U", "fliks", "-d", "postgres",
                        "-v", "ON_ERROR_STOP=1"],
            environment: pgEnv,
            timeout: 10,
            stdin: "SET log_min_error_statement = 'panic';\nALTER ROLE fliks PASSWORD '\(password)';\n"
        )
        guard result.succeeded else {
            throw PostgresError.authFailed("psql exited \(result.exitCode)")
        }
        try savePassword()
        try writeHba()
        try await reload()
    }

    /// The admin password file is gone while the cluster is already on scram: stop, reset the role
    /// password in single-user mode (statement on stdin, never logged), the caller starts again.
    private func resetPasswordSingleUser() async throws {
        logger.warning("The database password file is missing: resetting the role password")
        if await isPostmasterRunning() { try await stop() }
        let result = try await ProcessRunner.run(
            executable: binDir.appendingPathComponent("postgres"),
            arguments: ["--single", "-D", dataDir.path, "postgres"],
            environment: pgEnv,
            timeout: 30,
            stdin: "ALTER ROLE fliks PASSWORD '\(password)'\n"
        )
        guard result.succeeded else {
            throw PostgresError.authFailed("postgres --single exited \(result.exitCode)")
        }
    }

    /// Poll `pg_isready` for as long as the postmaster lives: crash recovery has no bound.
    private func waitForReady() async throws {
        // `pg_ctl -W` returns before `postmaster.pid` exists: "stopped" counts once it has.
        let pidFileDue = Date().addingTimeInterval(10)
        var seen = false
        while !(await isReady()) {
            if await hasStopped() {
                if seen || Date() > pidFileDue { throw PostgresError.exited }
            } else {
                seen = true
            }
            try await Task.sleep(for: .milliseconds(500))
        }
    }

    /// Write performance-tuned settings to postgresql.conf after initdb.
    private func tweakConfig() throws {
        let configFile = dataDir.appendingPathComponent("postgresql.conf")
        var config = try String(contentsOf: configFile, encoding: .utf8)

        // Shared with the Windows shell and `fliks-server db-start`: embedded-postgres.conf, bundled as a resource.
        guard let template = Bundle.main.url(forResource: "embedded-postgres", withExtension: "conf"),
              let tweaks = try? String(contentsOf: template, encoding: .utf8) else {
            throw PostgresError.initFailed("embedded-postgres.conf is missing from the app bundle")
        }
        config.append(tweaks.replacingOccurrences(of: "@LOG_DIR@", with: Paths.logsDir.path))
        try config.write(to: configFile, atomically: true, encoding: .utf8)
    }
}

// MARK: - Errors

enum PostgresError: LocalizedError {
    case initFailed(String)
    case startFailed(String)
    case createDBFailed(String)
    case authFailed(String)
    case roleFailed(String)
    case exited

    var errorDescription: String? {
        switch self {
        case .initFailed(let msg):    return "PostgreSQL init failed: \(msg)"
        case .startFailed(let msg):   return "PostgreSQL start failed: \(msg)"
        case .createDBFailed(let msg): return "Database creation failed: \(msg)"
        case .authFailed(let msg):    return "PostgreSQL password reset failed: \(msg)"
        case .roleFailed(let msg):    return "Database role setup failed: \(msg)"
        case .exited:                 return "PostgreSQL stopped during startup, see its log"
        }
    }
}
