using System;
using System.Diagnostics;
using System.IO;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using Homelab.Mira.Computer;

internal sealed class DesktopUpdateResult
{
    internal bool Clean;
    internal string Status, Version;
    internal string AvailableVersion { get { return Status == "available" ? Version : null; } }
    internal DesktopUpdateArtifact Artifact;
}

// Download and private pipe lifetime only. This child is never allowed to start an installer.
internal sealed class DesktopUpdateSession : IDisposable
{
    private readonly string package, origin, staging;
    private readonly ManualResetEvent stop = new ManualResetEvent(false);
    private int started;
    internal DesktopUpdateSession(string directory, string server, string temporaryParent)
    {
        if (!Path.IsPathRooted(directory) || !Path.IsPathRooted(temporaryParent)) throw new ArgumentException();
        package = directory; origin = DesktopSettings.Origin(server); staging = temporaryParent;
    }
    internal void Stop() { stop.Set(); }
    internal Task<DesktopUpdateResult> Run(bool checkOnly = false, Action<string> onDownload = null)
    {
        if (Interlocked.Exchange(ref started, 1) != 0) throw new InvalidOperationException();
        return Task.Run(delegate { return Execute(checkOnly, onDownload); });
    }
    private static DesktopUpdateResult ReadOffer(Stream input)
    {
        string header = DesktopUpdateArtifact.ReadHeader(input);
        if (header == "{\"status\":\"current\"}") return new DesktopUpdateResult { Status = "current" };
        if (header == "{\"status\":\"unavailable\"}") return new DesktopUpdateResult { Status = "unavailable" };
        var data = ConsentProtocol.Object(header);
        string status = "available";
        if (data.ContainsKey("status")) {
            ConsentProtocol.Keys(data, "version", "status");
            status = ConsentProtocol.Text(data, "status", 16);
            if (status != "publishing" && status != "unverified" && status != "failed") throw new InvalidDataException();
        } else ConsentProtocol.Keys(data, "version");
        string version = ConsentProtocol.Text(data, "version", 14);
        if (!Regex.IsMatch(version, @"\A[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}\z")) throw new InvalidDataException();
        return new DesktopUpdateResult { Status = status, Version = version };
    }
    private DesktopUpdateResult Execute(bool checkOnly, Action<string> onDownload)
    {
        WorkerJob child = null;
        Thread output = null, error = null;
        var finished = new ManualResetEvent(false);
        var clock = Stopwatch.StartNew();
        DesktopUpdateArtifact artifact = null, offered = null;
        DesktopUpdateResult result = null;
        int timeout = checkOnly ? 30000 : 300000;
        var receipt = new object();
        bool accepting = true;
        int failed = 0;
        bool clean = true, success = false;
        try {
            if (stop.WaitOne(0)) return new DesktopUpdateResult { Clean = true };
            clean = false;
            child = new WorkerJob(Path.Combine(package, "mira-computer.exe"), package, new[] { checkOnly ? "check-update" : "download-update", origin, "--supervised" });
            Stream stdout = child.Output, stderr = child.Error;
            output = new Thread(delegate() {
                try {
                    result = ReadOffer(stdout);
                    if (checkOnly || result.AvailableVersion == null) {
                        if (stdout.ReadByte() != -1) throw new InvalidDataException();
                        return;
                    }
                    if (onDownload != null) onDownload(result.Version);
                    var received = DesktopUpdateArtifact.Receive(stdout, staging, result.Version);
                    lock (receipt) {
                        if (accepting) offered = received;
                        else received.Dispose();
                    }
                }
                catch { Interlocked.Exchange(ref failed, 1); }
                finally { try { finished.Set(); } catch (ObjectDisposedException) { } }
            });
            error = new Thread(delegate() {
                try { var buffer = new byte[4096]; while (stderr.Read(buffer, 0, buffer.Length) > 0) { } }
                catch { Interlocked.Exchange(ref failed, 1); }
            });
            output.IsBackground = error.IsBackground = true;
            output.Start(); error.Start();
            while (!stop.WaitOne(20) && clock.ElapsedMilliseconds < timeout && !finished.WaitOne(0) && !child.Exited) { }
            child.Input.Dispose();
            var grace = Stopwatch.StartNew();
            while (!child.Exited && grace.ElapsedMilliseconds < 3000) Thread.Sleep(10);
            success = child.Exited && child.ExitCode == 0 && !stop.WaitOne(0) && clock.ElapsedMilliseconds < timeout;
        } catch { success = false; }
        finally {
            if (child != null) {
                clean = child.StopAndConfirm();
                if (output != null && !output.Join(1500)) clean = false;
                if (error != null && !error.Join(1500)) clean = false;
                child.Dispose();
            }
            lock (receipt) { accepting = false; artifact = offered; offered = null; }
            finished.Dispose();
        }
        bool valid = clean && success && Volatile.Read(ref failed) == 0;
        if (!valid) {
            if (artifact != null) artifact.Dispose();
            artifact = null;
            result = new DesktopUpdateResult { Status = !checkOnly && result != null && result.AvailableVersion != null ? "download_failed" : null };
        }
        if (artifact != null) {
            try { artifact.RequireFresh(); }
            catch { artifact.Dispose(); artifact = null; result.Status = "download_failed"; }
        }
        result.Clean = clean;
        result.Artifact = artifact;
        return result;
    }
    public void Dispose() { stop.Dispose(); }
}
