using System.Diagnostics;
using System.Text;
using Fliks.Tray.Utilities;

namespace Fliks.Tray.Services;

/// <summary>Environment injected into the engine and its fliks-server child.</summary>
internal sealed record ServerEnvironment(ushort Port, ushort DbPort, string DbPassword)
{
    public IReadOnlyDictionary<string, string> AsEnvironment()
    {
        // The tools pack + pg_dump/psql first on PATH: the engine and the server spawn them by name.
        var systemPath = Environment.GetEnvironmentVariable("PATH") ?? "";
        var path = string.Join(Path.PathSeparator,
            new[] { AppPaths.ToolsDir, AppPaths.PgBinDir, systemPath });

        return new Dictionary<string, string>
        {
            ["PORT"] = Port.ToString(),
            ["FLIKS_BIND"] = "127.0.0.1",
            ["DB_HOST"] = "127.0.0.1",
            ["DB_PORT"] = DbPort.ToString(),
            ["DB_USERNAME"] = "fliks_app",
            ["DB_PASSWORD"] = DbPassword,
            ["DB_NAME"] = "fliks",
            ["SERVE_STATIC_PATH"] = AppPaths.ClientDir,
            ["FLIKS_SUPERVISED"] = "1",
            ["FLIKS_CONF_DIR"] = AppPaths.ConfDir,
            ["FLIKS_TRANSCODE_DIR"] = AppPaths.TranscodeDir,
            ["PATH"] = path,
            ["FLIKS_CAST_DIR"] = AppPaths.CastDir,
        };
    }
}

/// <summary>The engine supervising fliks-server: spawn, monitor, crash recovery,
/// shutdown. The cwd is the writable data dir (images/ and backups/ of existing
/// installs live there).</summary>
internal sealed class ServerManager
{
    private Process? _process;
    private JobObject? _job;
    private FileStream? _logStream;
    private readonly object _logGate = new();
    private bool _intentionalStop;

    /// <summary>Fired when the server exits unexpectedly (non-zero, not stopped
    /// by us). The int is the exit code.</summary>
    public Action<int>? OnCrash { get; set; }

    public bool IsRunning => _process is { HasExited: false };

    public async Task StartAsync(ServerEnvironment config, CancellationToken ct)
    {
        _intentionalStop = false;
        Directory.CreateDirectory(AppPaths.DataDir);
        Directory.CreateDirectory(AppPaths.LogsDir);

        var engine = AppPaths.EngineExe ?? throw new FileNotFoundException($"fliks-engine.exe not found in {AppPaths.BinDir}");
        Log.Info($"server spawn: {engine} supervising fliks-server (cwd={AppPaths.DataDir})");
        var proc = new Process();
        proc.StartInfo.FileName = engine;
        // The engine owns the public port; fliks-server listens on port + 1 behind it.
        foreach (var a in new[] { "--supervise", "--public-listen", $"0.0.0.0:{config.Port}",
                     "--upstream", $"http://127.0.0.1:{config.Port + 1}", "--",
                     AppPaths.ServerExe })
            proc.StartInfo.ArgumentList.Add(a);
        proc.StartInfo.WorkingDirectory = AppPaths.DataDir;
        proc.StartInfo.UseShellExecute = false;
        proc.StartInfo.CreateNoWindow = true;
        proc.StartInfo.RedirectStandardOutput = true;
        proc.StartInfo.RedirectStandardError = true;
        foreach (var (k, v) in config.AsEnvironment()) proc.StartInfo.Environment[k] = v;

        // Windows doesn't kill children with their parent: the engine, the server
        // and their ffmpeg runs share a job, closed as soon as the engine exits.
        var job = new JobObject();
        proc.EnableRaisingEvents = true;
        proc.Exited += (_, _) =>
        {
            job.Dispose();
            var code = proc.ExitCode;
            Log.Info($"server exited: code={code} intentional={_intentionalStop}");
            if (code != 0 && !_intentionalStop) OnCrash?.Invoke(code);
        };

        proc.Start();
        try { job.Assign(proc); }
        catch (System.ComponentModel.Win32Exception) when (proc.HasExited) { /* Exited already closed it */ }
        _job = job;
        _logStream = OpenDailyLog();
        // Copy the child's raw bytes to the log — the server emits UTF-8, so passing
        // the bytes through untouched avoids any code-page transcode.
        PumpToLog(proc.StandardOutput.BaseStream);
        PumpToLog(proc.StandardError.BaseStream);
        _process = proc;

        try { await WaitForHttpReadyAsync(config.Port, proc, ct); }
        catch (InvalidOperationException) when (!proc.HasExited)
        {
            await StopAsync();
            throw;
        }
    }

    public async Task StopAsync()
    {
        _intentionalStop = true;
        var proc = _process;
        if (proc is null || proc.HasExited) { Cleanup(); return; }

        // Ctrl-C reaches the engine, fliks-server and their ffmpeg runs through the engine's console,
        // so the server drains (QoE flush, plugins, HTTP) before the engine exits.
        var signalled = ConsoleCtrl.SendCtrlC(proc.Id);
        if (!signalled) Log.Error("server stop: cannot signal the engine, killing it");
        if (!signalled || !await ExitedWithinAsync(proc, StopGrace))
        {
            Log.Info("server stop: the engine did not exit in time, killing the process tree");
            try { proc.Kill(entireProcessTree: true); } catch { /* already gone */ }
            await ExitedWithinAsync(proc, TimeSpan.FromSeconds(5));
        }
        _job?.Dispose();
        Cleanup();
    }

    // Above the engine's own STOP_TIMEOUT (25 s), the time it gives its server to drain and flush.
    private static readonly TimeSpan StopGrace = TimeSpan.FromSeconds(30);

    private static async Task<bool> ExitedWithinAsync(Process proc, TimeSpan timeout)
    {
        var deadline = DateTime.UtcNow + timeout;
        while (!proc.HasExited && DateTime.UtcNow < deadline) await Task.Delay(200);
        return proc.HasExited;
    }

    private void Cleanup()
    {
        lock (_logGate)
        {
            _logStream?.Dispose();
            _logStream = null;
        }
        _process = null;
        _job = null;
    }

    private static FileStream OpenDailyLog()
    {
        var file = Path.Combine(AppPaths.LogsDir, $"server-{DateTime.Now:yyyy-MM-dd}.log");
        var fs = new FileStream(file, FileMode.Append, FileAccess.Write, FileShare.ReadWrite);
        var header = Encoding.UTF8.GetBytes($"\n--- Fliks server started at {DateTime.Now:O} ---\n");
        fs.Write(header, 0, header.Length);
        fs.Flush();
        return fs;
    }

    /// <summary>Drain a child output stream into the log file (flushed per
    /// chunk, serialised with the sibling stream via _logGate).</summary>
    private void PumpToLog(Stream source) => _ = Task.Run(async () =>
    {
        var buffer = new byte[8192];
        try
        {
            int read;
            while ((read = await source.ReadAsync(buffer)) > 0)
            {
                lock (_logGate)
                {
                    _logStream?.Write(buffer, 0, read);
                    _logStream?.Flush();
                }
            }
        }
        catch
        {
            // Stream closed on process exit.
        }
    });

    /// <summary>Waits for the server while the engine lives: <c>/api/system/health</c> is 503 while it boots, or
    /// 502 from the front door.</summary>
    private static async Task WaitForHttpReadyAsync(ushort port, Process engine, CancellationToken ct)
    {
        using var http = new HttpClient();
        var url = $"http://127.0.0.1:{port}/api/system/health";
        while (!engine.HasExited)
        {
            HttpResponseMessage? response = null;
            try { response = await http.GetAsync(url, ct); }
            catch when (!ct.IsCancellationRequested)
            {
                // Connection refused — not up yet.
            }
            if (response is not null)
            {
                var status = (int)response.StatusCode;
                if (status is not (502 or 503 or 504)) return;
                // The front door counts the server's exits on its 502: a count, so a slow disk never trips it.
                if (status == 502 && response.Headers.TryGetValues("X-Fliks-Host-Exits", out var values)
                    && int.TryParse(values.First(), out var exits) && exits >= 3)
                    break;
            }
            await Task.Delay(1000, ct);
        }
        throw new InvalidOperationException("Server stopped during startup, see its log");
    }
}
