using System.Diagnostics;
using Fliks.Tray.Services;
using Fliks.Tray.Utilities;

namespace Fliks.Tray.State;

/// <summary>Orchestrates the full server lifecycle: PostgreSQL → engine + fliks-server
/// → ready, with crash recovery and a periodic Postgres health check.</summary>
internal sealed class AppState
{
    public ConfigStore Config { get; } = new();
    private readonly PostgresManager _postgres;
    private readonly ServerManager _server = new();
    private System.Threading.Timer? _healthTimer;
    // Startup or crash restart in flight; shutdown cancels and awaits it so
    // neither can spawn the server or postgres after the stop.
    private CancellationTokenSource _lifetime = new();
    private Task _startup = Task.CompletedTask;

    private ServerState _state = ServerState.Stopped;

    public ServerState State
    {
        get => _state;
        private set { _state = value; StateChanged?.Invoke(value); }
    }

    /// <summary>Raised (on a background thread) whenever the state changes; the
    /// tray marshals it onto the UI thread.</summary>
    public event Action<ServerState>? StateChanged;

    private bool _openWhenReady;

    public AppState(bool openBrowserWhenReady)
    {
        _postgres = new PostgresManager(Config.PgPort);
        _openWhenReady = openBrowserWhenReady;
        _server.OnCrash = HandleServerCrash;
    }

    // Off the UI context: Quit() blocks the UI thread while shutdown awaits this.
    public Task StartAllAsync()
    {
        var ct = _lifetime.Token;
        return _startup = Task.Run(() => StartCoreAsync(ct));
    }

    private async Task StartCoreAsync(CancellationToken ct)
    {
        try
        {
            AppPaths.EnsureStructure();
            AppPaths.PruneLogs();
            Log.Info($"startup: exe={Environment.ProcessPath} repoRoot={AppPaths.RepoRoot ?? "(installed)"}");
            Log.Info($"paths: bin={AppPaths.BinDir} pgBin={AppPaths.PgBinDir} client={AppPaths.ClientDir} data={AppPaths.AppData}");

            State = ServerState.StartingPostgres;
            Log.Info("postgres: initialize");
            await _postgres.InitializeAsync();
            Log.Info("postgres: start");
            await _postgres.StartAsync(ct);
            ct.ThrowIfCancellationRequested();
            Log.Info("postgres: create database");
            await _postgres.CreateDatabaseIfNeededAsync();

            State = ServerState.StartingServer;
            Log.Info("server: start");
            ct.ThrowIfCancellationRequested();
            await _server.StartAsync(new ServerEnvironment(Config.Port, Config.PgPort, _postgres.DbPassword), ct);

            State = ServerState.Running;
            Log.Info("running");
            StartHealthChecks();

            if (_openWhenReady)
            {
                _openWhenReady = false;
                OpenInBrowser();
            }
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            Log.Info("startup cancelled by shutdown");
        }
        catch (Exception ex)
        {
            Log.Error($"startup failed: {ex}");
            State = ServerState.Errored(ex.Message);
            // Lets a running installer stop waiting for the server.
            if (EventWaitHandle.TryOpenExisting("Fliks.Setup.ServerStartFailed", out var setup))
                using (setup) setup.Set();
        }
    }

    // How long the server drains before Postgres is signalled anyway, once the OS is counting down.
    private static readonly TimeSpan SessionEndDrain = TimeSpan.FromSeconds(3);

    public async Task ShutdownAsync(bool sessionEnding = false)
    {
        State = ServerState.Stopping;
        _healthTimer?.Dispose();
        _healthTimer = null;
        _lifetime.Cancel();
        try { await _startup; } catch { /* cancelled */ }
        _lifetime = new CancellationTokenSource();
        var server = _server.StopAsync();
        if (sessionEnding) await Task.WhenAny(server, Task.Delay(SessionEndDrain));
        else await server;
        await _postgres.StopAsync();
        await server;
        State = ServerState.Stopped;
    }

    public async Task RestartAsync()
    {
        await ShutdownAsync();
        await StartAllAsync();
    }

    public void OpenInBrowser() => OpenInBrowser(Config.Port);

    public static void OpenInBrowser(ushort port)
    {
        try
        {
            Process.Start(new ProcessStartInfo($"http://localhost:{port}")
            {
                UseShellExecute = true,
            });
        }
        catch (Exception ex)
        {
            Log.Error($"open browser failed: {ex.Message}");
        }
    }

    public void OpenLogsFolder()
    {
        Directory.CreateDirectory(AppPaths.LogsDir);
        Process.Start(new ProcessStartInfo(AppPaths.LogsDir) { UseShellExecute = true });
    }

    private void HandleServerCrash(int exitCode)
    {
        State = ServerState.Errored($"Server crashed (exit {exitCode})");
        var ct = _lifetime.Token;
        _startup = Task.Run(async () =>
        {
            await Task.Delay(3000, ct);
            if (State.Phase != ServerPhase.Error) return;
            State = ServerState.StartingServer;
            try
            {
                await _server.StartAsync(new ServerEnvironment(Config.Port, Config.PgPort, _postgres.DbPassword), ct);
                State = ServerState.Running;
            }
            catch (OperationCanceledException) when (ct.IsCancellationRequested) { }
            catch (Exception ex)
            {
                State = ServerState.Errored(ex.Message);
            }
        });
    }

    private void StartHealthChecks()
    {
        _healthTimer = new System.Threading.Timer(async _ =>
        {
            if (State.Phase != ServerPhase.Running || !_postgres.HasStopped()) return;
            Log.Info("postgres has stopped, restarting");
            await RestartAsync();
        }, null, TimeSpan.FromSeconds(10), TimeSpan.FromSeconds(10));
    }
}
