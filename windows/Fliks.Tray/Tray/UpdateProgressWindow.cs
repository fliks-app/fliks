using System.Runtime.InteropServices;
using Fliks.Setup;

namespace Fliks.Tray.Tray;

/// <summary>Progress of an update started from the tray, in the installer's look; shown until the
/// process exits to install it.</summary>
internal sealed class UpdateProgressWindow : Form
{
    private readonly Label _step;
    private readonly PillBar _bar = new() { Anchor = AnchorStyles.None };
    private readonly float _scale;

    public UpdateProgressWindow(string? version)
    {
        Text = "Updating Fliks Server";
        Icon = TrayApplicationContext.LoadIcon(new Size(256, 256));
        FormBorderStyle = FormBorderStyle.None;
        StartPosition = FormStartPosition.CenterScreen;
        ShowInTaskbar = true;
        TopMost = true;
        BackColor = Theme.Background;
        AutoScaleMode = AutoScaleMode.None;
        using (var g = Graphics.FromHwnd(IntPtr.Zero)) _scale = g.DpiX / 96f;
        ClientSize = new Size(S(440), S(300));

        var logo = new PictureBox
        {
            Image = Icon.ToBitmap(),
            SizeMode = PictureBoxSizeMode.Zoom,
            Size = new Size(S(72), S(72)),
            Anchor = AnchorStyles.None,
            Margin = Pad(0, 14),
        };
        var title = Label(new Font("Segoe UI Semibold", 15f), Theme.Foreground, Text);
        title.Margin = Pad(0, 4);
        var hint = Label(new Font("Segoe UI", 9.5f), Theme.Muted, $"Version {version}");
        hint.Margin = Pad(0, 24);
        _step = Label(new Font("Segoe UI", 10f), Theme.Foreground, "");
        _step.Margin = Pad(0, 12);
        _bar.Size = new Size(S(300), S(8));

        var layout = new TableLayoutPanel
        {
            Dock = DockStyle.Fill,
            ColumnCount = 1,
            Padding = new Padding(S(32)),
        };
        layout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100f));
        layout.RowStyles.Add(new RowStyle(SizeType.Percent, 50f));
        foreach (var c in new Control[] { logo, title, hint, _step, _bar })
        {
            layout.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            layout.Controls.Add(c, 0, layout.RowStyles.Count - 1);
        }
        layout.RowStyles.Add(new RowStyle(SizeType.Percent, 50f));
        layout.RowCount = layout.RowStyles.Count;
        Controls.Add(layout);
        Report(0);
    }

    public void Report(int percent)
    {
        if (IsDisposed) return;
        _step.Text = $"Downloading… {percent}%";
        _bar.Value = percent / 100f;
    }

    public void Installing()
    {
        _step.Text = "Installing…";
        _bar.Indeterminate = true;
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        // Windows 11 rounds and borders the borderless window; older builds ignore both.
        var round = DwmRound;
        _ = DwmSetWindowAttribute(Handle, DwmCornerPreference, ref round, sizeof(int));
        var border = ColorTranslator.ToWin32(Theme.Track);
        _ = DwmSetWindowAttribute(Handle, DwmBorderColor, ref border, sizeof(int));
    }

    private int S(int px) => (int)Math.Round(px * _scale);
    private Padding Pad(int top, int bottom) => new(0, S(top), 0, S(bottom));

    private Label Label(Font font, Color color, string text) => new()
    {
        AutoSize = true,
        Anchor = AnchorStyles.None,
        TextAlign = ContentAlignment.MiddleCenter,
        Font = font,
        ForeColor = color,
        Text = text,
    };

    private const int DwmCornerPreference = 33;
    private const int DwmBorderColor = 34;
    private const int DwmRound = 2;

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);
}
