using System.Diagnostics;
using System.Text;

namespace Fliks.Tray.Utilities;

internal readonly record struct ProcessResult(int ExitCode, string Stdout, string Stderr)
{
    public bool Succeeded => ExitCode == 0;
}

/// <summary>Async wrapper around <see cref="Process"/> for the CLI tools
/// (initdb, pg_ctl, psql, createdb) with output capture. Waits as long as the
/// process lives: a busy disk is not a failure.</summary>
internal static class ProcessRunner
{
    /// <param name="captureOutput">Capture stdout/stderr. Set false for
    /// `pg_ctl start`: it spawns a long-lived postgres child that inherits the
    /// redirected pipe handles, so with capture on, WaitForExit blocks on the
    /// stream EOF until the timeout and the process-tree kill takes postgres
    /// down with it. Without redirection, pg_ctl detaches postgres and returns
    /// immediately. A cancelled call then kills the tool alone, not what it started.</param>
    /// <param name="stdin">Written to the child's standard input, then closed (keeps secrets out of argv).</param>
    public static async Task<ProcessResult> RunAsync(
        string executable,
        IEnumerable<string> arguments,
        IReadOnlyDictionary<string, string>? environment = null,
        string? workingDirectory = null,
        bool captureOutput = true,
        JobObject? job = null,
        string? stdin = null,
        CancellationToken ct = default)
    {
        using var process = new Process();
        process.StartInfo.FileName = executable;
        foreach (var arg in arguments) process.StartInfo.ArgumentList.Add(arg);
        process.StartInfo.UseShellExecute = false;
        process.StartInfo.CreateNoWindow = true;
        process.StartInfo.RedirectStandardOutput = captureOutput;
        process.StartInfo.RedirectStandardError = captureOutput;
        process.StartInfo.RedirectStandardInput = stdin is not null;
        if (stdin is not null) process.StartInfo.StandardInputEncoding = new UTF8Encoding(false);
        if (captureOutput)
        {
            // Decode tool output as UTF-8, not the Windows ANSI code page.
            process.StartInfo.StandardOutputEncoding = Encoding.UTF8;
            process.StartInfo.StandardErrorEncoding = Encoding.UTF8;
        }
        if (workingDirectory is not null) process.StartInfo.WorkingDirectory = workingDirectory;
        if (environment is not null)
            foreach (var (k, v) in environment) process.StartInfo.Environment[k] = v;

        var stdout = new StringBuilder();
        var stderr = new StringBuilder();
        if (captureOutput)
        {
            process.OutputDataReceived += (_, e) => { if (e.Data is not null) stdout.AppendLine(e.Data); };
            process.ErrorDataReceived += (_, e) => { if (e.Data is not null) stderr.AppendLine(e.Data); };
        }

        process.Start();
        try { job?.Assign(process); }
        catch (System.ComponentModel.Win32Exception ex) { Log.Error($"job assignment failed for {executable}: {ex.Message}"); }
        if (stdin is not null)
        {
            try { await process.StandardInput.WriteAsync(stdin); }
            catch (IOException) { /* the child exited before reading it: the exit code tells */ }
            finally { process.StandardInput.Close(); }
        }
        if (captureOutput)
        {
            process.BeginOutputReadLine();
            process.BeginErrorReadLine();
        }

        try
        {
            await process.WaitForExitAsync(ct);
        }
        catch (OperationCanceledException)
        {
            try { process.Kill(entireProcessTree: captureOutput); } catch { /* already gone */ }
            throw;
        }

        return new ProcessResult(
            process.ExitCode,
            stdout.ToString().Trim(),
            stderr.ToString().Trim());
    }
}
