import Foundation
import os

/// Manages the fliks-engine supervisor and its fliks-server child: spawn,
/// monitor, crash recovery, and clean shutdown.
///
/// The cwd is `~/Library/Application Support/Fliks Server/data/`: existing
/// installs keep `images/` and `backups/` there.
actor ServerManager {

    private let logger = Logger(subsystem: "app.fliks.macos", category: "Server")

    private var process: Process?
    private var stdoutPipe: Pipe?
    private var stderrPipe: Pipe?
    private var logFileHandle: FileHandle?
    private var isIntentionallyStopping = false

    /// Callback fired on the main actor when the server crashes unexpectedly.
    var onCrash: (@Sendable (Int32) -> Void)?

    // MARK: - Public API

    /// Spawn the engine, which runs fliks-server behind it.
    func start(config: ServerEnvironment) async throws {
        isIntentionallyStopping = false

        try prepareWorkingDirectory()

        logger.info("Starting the server on port \(config.port)...")

        guard let engine = Paths.engineBinary, let server = Paths.serverBinary else { throw ServerError.missingEngine }
        let proc = Process()
        proc.executableURL = engine
        // The engine owns the public port; fliks-server listens on port + 1 behind it.
        proc.arguments = ["--supervise", "--public-listen", "0.0.0.0:\(config.port)",
                          "--upstream", "http://127.0.0.1:\(config.port + 1)",
                          "--", server.path]
        proc.currentDirectoryURL = Paths.dataDir
        proc.environment = config.asEnvironment

        let stdout = Pipe()
        let stderr = Pipe()
        proc.standardOutput = stdout
        proc.standardError = stderr
        self.stdoutPipe = stdout
        self.stderrPipe = stderr

        // Write server logs to daily file + os_log.
        try? Paths.ensureDirectory(Paths.logsDir)
        let logHandle = Self.openLogFile(Paths.logsDir)
        self.logFileHandle = logHandle

        let handleOutput = { [logger] (pipe: Pipe) in
            pipe.fileHandleForReading.readabilityHandler = { handle in
                let data = handle.availableData
                guard !data.isEmpty else { return }
                logHandle?.write(data)
                if let line = String(data: data, encoding: .utf8) {
                    logger.info("server: \(line)")
                }
            }
        }
        handleOutput(stdout)
        handleOutput(stderr)

        // Crash recovery handler.
        let intentionalCheck = { @Sendable [weak self] in
            await self?.isIntentionallyStopping ?? true
        }
        let crashCallback = onCrash
        proc.terminationHandler = { process in
            // The engine leads its own process group, which every ffmpeg it
            // spawns joins. An engine that dies without its shutdown hooks
            // (SIGKILL, crash) leaves them running, an ffmpeg still writing
            // into the transcode cache the next server serves from.
            kill(-process.processIdentifier, SIGKILL)
            let code = process.terminationStatus
            Task {
                let intentional = await intentionalCheck()
                if code != 0 && !intentional {
                    crashCallback?(code)
                }
            }
        }

        try proc.run()
        self.process = proc
        logger.info("Engine process started (PID \(proc.processIdentifier))")

        // Wait for the HTTP server to respond.
        try await waitForHTTPReady(port: config.port, engine: proc)
        logger.info("Server is ready at http://localhost:\(config.port)")
    }

    /// Above the engine's own `STOP_TIMEOUT` (25 s), the time it gives its server to drain and flush.
    private static let stopGrace: TimeInterval = 30

    /// Gracefully stop the engine and its server.
    func stop() async {
        isIntentionallyStopping = true
        guard let proc = process, proc.isRunning else { return }

        logger.info("Stopping the engine (PID \(proc.processIdentifier))...")
        proc.terminate() // SIGTERM

        let deadline = Date().addingTimeInterval(Self.stopGrace)
        while proc.isRunning && Date() < deadline {
            try? await Task.sleep(for: .milliseconds(200))
        }

        if proc.isRunning {
            logger.warning("The engine did not exit in time — sending SIGKILL")
            kill(proc.processIdentifier, SIGKILL)
        }

        self.process = nil
        self.stdoutPipe = nil
        self.stderrPipe = nil
        self.logFileHandle?.closeFile()
        self.logFileHandle = nil
    }

    var isRunning: Bool {
        process?.isRunning ?? false
    }

    // MARK: - Private

    /// Open (or create) the daily server log file for appending.
    /// File name: `server-2026-05-15.log`
    private static func openLogFile(_ baseDir: URL) -> FileHandle? {
        let fm = FileManager.default
        let dateStr = Self.dayFormatter.string(from: Date())
        let url = baseDir.appendingPathComponent("server-\(dateStr).log")
        if !fm.fileExists(atPath: url.path) {
            fm.createFile(atPath: url.path, contents: nil)
        }
        let handle = try? FileHandle(forWritingTo: url)
        handle?.seekToEndOfFile()
        let header = "\n--- Fliks server started at \(ISO8601DateFormatter().string(from: Date())) ---\n"
        handle?.write(header.data(using: .utf8) ?? Data())
        return handle
    }

    private static let dayFormatter: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "yyyy-MM-dd"
        return f
    }()

    /// Create the data directory and drop the code symlinks a 4.x install left in it.
    private func prepareWorkingDirectory() throws {
        try Paths.ensureDirectory(Paths.dataDir)
        for name in ["dist", "node_modules", "package.json"] {
            try? FileManager.default.removeItem(at: Paths.dataDir.appendingPathComponent(name))
        }
    }

    /// Poll `/api/system/health` until the server answers: during boot it is 503, or 502 from the front door.
    /// Waits as long as the engine lives: a backup and a migration have no bound on a slow disk.
    private func waitForHTTPReady(port: UInt16, engine: Process) async throws {
        let url = URL(string: "http://localhost:\(port)/api/system/health")!

        while engine.isRunning {
            // A refused connection is no answer yet.
            let response = try? await URLSession.shared.data(from: url).1 as? HTTPURLResponse
            if let response {
                if ![502, 503, 504].contains(response.statusCode) { return }
                // The front door counts the server's exits on its 502: a count, so a slow disk never trips it.
                let exits = response.value(forHTTPHeaderField: "X-Fliks-Host-Exits").flatMap { Int($0) }
                if response.statusCode == 502, (exits ?? 0) >= 3 {
                    await stop()
                    break
                }
            }
            try await Task.sleep(for: .seconds(1))
        }
        throw ServerError.exited
    }
}

// MARK: - Environment

/// All environment variables needed by fliks-server and the engine.
struct ServerEnvironment {
    let port: UInt16
    let dbPort: UInt16
    let dbPassword: String

    var asEnvironment: [String: String] {
        // Build PATH: tools pack + pg_dump/psql + Homebrew + system essentials.
        let toolsBin = Paths.toolsDir.path
        let pgBin = Paths.pgBinDir.path
        let systemPath = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"

        var env: [String: String] = [
            "PORT": String(port),
            "FLIKS_BIND": "127.0.0.1",
            "DB_HOST": "localhost",
            "DB_PORT": String(dbPort),
            "DB_USERNAME": "fliks_app",
            "DB_PASSWORD": dbPassword,
            "DB_NAME": "fliks",
            "SERVE_STATIC_PATH": Paths.effectiveClientDir.path,
            "FLIKS_CONF_DIR": Paths.confDir.path,
            "PATH": "\(toolsBin):\(pgBin):\(systemPath)",
            "FLIKS_CAST_DIR": Paths.effectiveCastDir.path,
        ]
        return env
    }
}

// MARK: - Errors

enum ServerError: LocalizedError {
    case exited
    case missingEngine

    var errorDescription: String? {
        switch self {
        case .exited: "Server stopped during startup, see its log"
        case .missingEngine: "fliks-engine is missing from the app bundle"
        }
    }
}
