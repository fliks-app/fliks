using Fliks.Tray.Services;
using Fliks.Tray.State;
using Fliks.Tray.Tray;
using Velopack;

namespace Fliks.Tray;

internal static class Program
{
    [STAThread]
    private static void Main(string[] args)
    {
        // Install/update/uninstall hooks run and exit here, before any single-instance check.
        VelopackApp.Build()
            .OnBeforeUninstallFastCallback(_ => StartupRegistry.SetEnabled(false))
            .Run();

        var autostart = args.Contains(StartupRegistry.LaunchArg);
        // Single instance: a second launch only opens the browser on the running server.
        using var mutex = new Mutex(initiallyOwned: true, "Fliks.Tray.SingleInstance", out var isNew);
        if (!isNew)
        {
            var quitting = EventWaitHandle.TryOpenExisting(TrayApplicationContext.QuittingEvent, out _);
            if (!autostart && !quitting) AppState.OpenInBrowser(new ConfigStore().Port);
            return;
        }
        // Rewrites an existing login entry with the current exe path and the autostart flag.
        if (StartupRegistry.IsEnabled) StartupRegistry.SetEnabled(true);

        ApplicationConfiguration.Initialize();
        Application.Run(new TrayApplicationContext(openBrowserWhenReady: !autostart));
    }
}
