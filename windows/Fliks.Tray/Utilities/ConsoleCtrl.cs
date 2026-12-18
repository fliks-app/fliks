using System.Runtime.InteropServices;

namespace Fliks.Tray.Utilities;

/// <summary>Sends Ctrl-C to the console of a windowless child. The tray has no console, so it attaches
/// to the child's for the length of the call; its own handler swallows the event.</summary>
internal static class ConsoleCtrl
{
    private delegate bool HandlerRoutine(uint ctrlType);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool AttachConsole(uint processId);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool FreeConsole();

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetConsoleCtrlHandler(HandlerRoutine handler, bool add);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GenerateConsoleCtrlEvent(uint ctrlEvent, uint processGroupId);

    [DllImport("kernel32.dll")]
    private static extern IntPtr GetStdHandle(int stdHandle);

    [DllImport("kernel32.dll")]
    private static extern bool SetStdHandle(int stdHandle, IntPtr handle);

    // stdin, stdout, stderr.
    private static readonly int[] StdHandles = { -10, -11, -12 };

    private const uint CtrlCEvent = 0;
    private static readonly object Gate = new();

    private static readonly ManualResetEventSlim Handled = new(false);

    // A registered routine, unlike an ignore flag, is not inherited by children. FreeConsole resets
    // the handler table, so SendCtrlC waits for this to run before freeing the console.
    private static readonly HandlerRoutine SwallowCtrlC = ctrlType =>
    {
        if (ctrlType != CtrlCEvent) return false;
        Handled.Set();
        return true;
    };

    public static bool SendCtrlC(int processId)
    {
        lock (Gate)
        {
            var saved = Array.ConvertAll(StdHandles, GetStdHandle);
            if (!AttachConsole((uint)processId))
            {
                Log.Error($"AttachConsole({processId}) failed: {Marshal.GetLastWin32Error()}");
                return false;
            }
            try
            {
                // AttachConsole drops the handlers registered before it: one set earlier lets Ctrl-C kill the tray.
                SetConsoleCtrlHandler(SwallowCtrlC, true);
                Handled.Reset();
                if (!GenerateConsoleCtrlEvent(CtrlCEvent, 0)) return false;
                if (!Handled.Wait(TimeSpan.FromSeconds(2))) Log.Error($"Ctrl-C handler did not run for {processId}");
                return true;
            }
            finally
            {
                FreeConsole();
                // FreeConsole keeps the dead console's handles as std handles, which the next spawn inherits.
                for (var i = 0; i < StdHandles.Length; i++) SetStdHandle(StdHandles[i], saved[i]);
            }
        }
    }
}
