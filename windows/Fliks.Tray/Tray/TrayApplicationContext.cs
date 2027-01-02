using System.Reflection;
using Fliks.Tray.Services;
using Fliks.Tray.State;
using Fliks.Tray.Utilities;

namespace Fliks.Tray.Tray;

/// <summary>The tray: a <see cref="NotifyIcon"/> with a native menu that
/// drives the <see cref="AppState"/> orchestrator. State changes arrive on a
/// background thread and are marshalled onto the UI thread.</summary>
internal sealed class TrayApplicationContext : ApplicationContext
{
    private readonly AppState _app;
    private readonly NotifyIcon _icon;
    private readonly SynchronizationContext _ui;

    private readonly NativeMenu _menu = new();
    private readonly NativeMenu.Item _status;
    private readonly NativeMenu.Item _open;
    private readonly NativeMenu.Item _startAtLogin;
    private readonly NativeMenu.Item _restart;
    private readonly NativeMenu.Item _update;
    private readonly NativeMenu.Item _quit;
    private readonly SessionEndWindow _sessionEnd;
    // Named so a second launch can tell this instance is on its way out.
    private EventWaitHandle? _quitting;
    private readonly UpdateService _updates = new();
    private readonly System.Windows.Forms.Timer _updateTimer = new() { Interval = 30_000 };

    public TrayApplicationContext(bool openBrowserWhenReady)
    {
        _app = new AppState(openBrowserWhenReady);
        // Built here: Current is still null before the first Control, and a bare context posts to the pool.
        _ui = new WindowsFormsSynchronizationContext();

        NativeMenu.FollowSystemTheme();
        _status = _menu.Add("");
        _status.Enabled = false;
        _menu.AddSeparator();
        _open = _menu.Add("Open Fliks", _app.OpenInBrowser);
        _update = _menu.Add("", () => _ = UpdateAsync());
        _update.Visible = false;
        _startAtLogin = _menu.Add("Start at Login", ToggleStartAtLogin);
        _startAtLogin.Checked = StartupRegistry.IsEnabled;
        _menu.AddSeparator();
        _restart = _menu.Add("Restart Server", () => _ = _app.RestartAsync());
        _menu.Add("View Logs…", _app.OpenLogsFolder);
        _menu.AddSeparator();
        _quit = _menu.Add("Quit Fliks", () => _ = Quit());

        _icon = new NotifyIcon
        {
            Icon = LoadIcon(SystemInformation.SmallIconSize),
            Text = "Fliks",
            Visible = true,
        };
        _icon.MouseUp += (_, e) => { if (e.Button == MouseButtons.Right) _menu.ShowAtCursor(); };
        _icon.DoubleClick += (_, _) => _app.OpenInBrowser();

        _app.StateChanged += OnStateChanged;
        // Logoff / OS shutdown: stop postgres cleanly instead of letting it be killed.
        _sessionEnd = new SessionEndWindow(ServerState.Stopping.DisplayText, () => Quit().Wait());
        Render(_app.State);

        _updateTimer.Tick += async (_, _) =>
        {
            _updateTimer.Interval = (int)TimeSpan.FromHours(6).TotalMilliseconds;
            await CheckForUpdateAsync();
        };
        _updateTimer.Start();

        _ = _app.StartAllAsync();
    }

    private void OnStateChanged(ServerState state) => _ui.Post(_ => Render(state), null);

    private void Render(ServerState state)
    {
        _status.Text = state.DisplayText;
        // NotifyIcon tooltip is capped at 63 chars.
        _icon.Text = state.DisplayText.Length > 63
            ? state.DisplayText[..63]
            : state.DisplayText;
        _open.Enabled = state.Phase == ServerPhase.Running;
        _restart.Enabled = !state.IsStarting && state.Phase != ServerPhase.Stopping;

        if (state.Phase == ServerPhase.Error)
        {
            _icon.ShowBalloonTip(10000, "Fliks failed to start",
                state.Message ?? "Unknown error — see the tray-*.log in the logs folder.",
                ToolTipIcon.Error);
        }
    }

    private async Task CheckForUpdateAsync()
    {
        if (_update.Visible || !await _updates.CheckAsync()) return;
        _update.Text = $"Update to {_updates.AvailableVersion}";
        _update.Visible = true;
        _icon.ShowBalloonTip(10000, "Fliks Server update",
            $"Version {_updates.AvailableVersion} is available from the tray menu.", ToolTipIcon.Info);
    }

    private async Task UpdateAsync()
    {
        _update.Enabled = false;
        using var progress = new UpdateProgressWindow(_updates.AvailableVersion);
        progress.Show();
        try
        {
            await _updates.DownloadAsync(p => _ui.Post(_ => progress.Report(p), null));
            progress.Installing();
            _updateTimer.Stop();
            await Task.Run(() => _app.ShutdownAsync());
            _icon.Visible = false;
            _updates.ApplyAndRestart();
        }
        catch (Exception ex)
        {
            Log.Error($"update failed: {ex}");
            _update.Enabled = true;
            _icon.ShowBalloonTip(10000, "Fliks Server update failed", ex.Message, ToolTipIcon.Error);
            if (_app.State.Phase == ServerPhase.Stopped) _ = _app.StartAllAsync();
        }
    }

    private void ToggleStartAtLogin()
    {
        var enabled = !_startAtLogin.Checked;
        StartupRegistry.SetEnabled(enabled);
        _startAtLogin.Checked = StartupRegistry.IsEnabled;
    }

    public const string QuittingEvent = "Fliks.Tray.Quitting";

    // The icon stays, saying "Stopping", until the server and Postgres are down.
    // Menu and session end alike: the app exits once stopped, even if the logoff is then cancelled.
    private Task Quit()
    {
        var stopped = _app.QuitAsync();
        if (_quitting is not null) return stopped;
        _quit.Enabled = false;
        _update.Enabled = false;
        _quitting = new EventWaitHandle(false, EventResetMode.ManualReset, QuittingEvent);
        stopped.ContinueWith(_ => _ui.Post(_ => Exit(), null));
        return stopped;
    }

    private void Exit()
    {
        _icon.Visible = false;
        _icon.Dispose();
        _menu.Dispose();
        _sessionEnd.DestroyHandle();
        ExitThread();
    }

    internal static Icon LoadIcon(Size size)
    {
        try
        {
            var asm = Assembly.GetExecutingAssembly();
            var name = asm
                .GetManifestResourceNames()
                .FirstOrDefault(n => n.EndsWith("fliks.ico", StringComparison.OrdinalIgnoreCase));
            if (name is not null)
            {
                using var stream = asm.GetManifestResourceStream(name);
                if (stream is not null) return new Icon(stream, size);
            }
            // Fallback: the exe's own embedded ApplicationIcon.
            if (Environment.ProcessPath is { } exe)
            {
                var extracted = Icon.ExtractAssociatedIcon(exe);
                if (extracted is not null) return extracted;
            }
        }
        catch
        {
            // Fall through to the system default.
        }
        return SystemIcons.Application;
    }
}
