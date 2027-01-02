using System.Runtime.InteropServices;

namespace Fliks.Tray.Tray;

/// <summary>A hidden window that holds a logoff or shutdown until <c>stop</c> returns: Windows shows
/// <c>reason</c> meanwhile and leaves forcing it to the user.</summary>
internal sealed class SessionEndWindow : NativeWindow
{
    private const int WmQueryEndSession = 0x0011;
    private const int WmEndSession = 0x0016;
    private readonly string _reason;
    private readonly Action _stop;

    public SessionEndWindow(string reason, Action stop)
    {
        _reason = reason;
        _stop = stop;
        CreateHandle(new CreateParams());
    }

    protected override void WndProc(ref Message m)
    {
        switch (m.Msg)
        {
            case WmQueryEndSession:
                ShutdownBlockReasonCreate(Handle, _reason);
                m.Result = 1;
                return;
            case WmEndSession:
                // False when another app cancelled the shutdown.
                try
                {
                    if (m.WParam != 0) _stop();
                }
                finally
                {
                    ShutdownBlockReasonDestroy(Handle);
                }
                m.Result = 0;
                return;
        }
        base.WndProc(ref m);
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern bool ShutdownBlockReasonCreate(IntPtr hwnd, string reason);
    [DllImport("user32.dll")] private static extern bool ShutdownBlockReasonDestroy(IntPtr hwnd);
}
