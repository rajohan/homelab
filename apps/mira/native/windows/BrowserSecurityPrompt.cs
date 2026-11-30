using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Diagnostics.Eventing.Reader;
using System.Globalization;
using System.Linq;
using System.Security;

// Windows publishes CTAP operation boundaries in the WebAuthN channel, under
// the initiating WebView2 browser process. Do not read event payloads, inspect
// authenticator windows or subscribe to activity from other applications.
internal sealed class BrowserSecurityPrompt : IDisposable
{
    private EventLogWatcher watcher;
    private uint processId;
    private bool closed;
    private readonly Dictionary<long,long> active = new Dictionary<long,long>();

    internal void Start(uint browserProcess)
    {
        if (processId != 0 || browserProcess == 0) return;
        processId = browserProcess;
        try {
            string filter = "*[System[Provider[@Name='Microsoft-Windows-WebAuthN'] and Execution[@ProcessID=" +
                browserProcess.ToString(CultureInfo.InvariantCulture) +
                "] and (EventID=1000 or EventID=1001 or EventID=1002 or EventID=1003 or EventID=1004 or EventID=1005)]]";
            var query = new EventLogQuery("Microsoft-Windows-WebAuthN/Operational", PathType.LogName, filter);
            watcher = new EventLogWatcher(query, null, false);
            watcher.EventRecordWritten += Notice;
            watcher.Enabled = true;
        } catch (EventLogException) { Dispose(); }
        catch (UnauthorizedAccessException) { Dispose(); }
        catch (SecurityException) { Dispose(); }
    }
    private void Notice(object source, EventRecordWrittenEventArgs args)
    {
        // Use the system envelope only. The payload can contain authentication data.
        try {
            using (var record = args.EventRecord) {
                lock (active) {
                    if (closed) return;
                    if (args.EventException != null) { active.Clear(); return; }
                    if (record == null || record.ProcessId != processId || !record.ThreadId.HasValue) return;
                    int id = record.Id;
                    long operation = (long)record.ThreadId.Value * 2 + (id >= 1003 ? 1 : 0);
                    if (id == 1000 || id == 1003) {
                        if (active.Count < 16 || active.ContainsKey(operation))
                            active[operation] = Stopwatch.GetTimestamp() + 600 * Stopwatch.Frequency;
                    } else active.Remove(operation);
                }
            }
        } catch (EventLogException) { lock (active) active.Clear(); }
        catch (UnauthorizedAccessException) { lock (active) active.Clear(); }
    }
    internal bool Pending
    {
        get {
            lock (active) {
                long now = Stopwatch.GetTimestamp();
                foreach (var old in active.Where(item => item.Value <= now).Select(item => item.Key).ToArray())
                    active.Remove(old);
                return active.Count != 0;
            }
        }
    }
    public void Dispose()
    {
        lock (active) { closed = true; active.Clear(); }
        if (watcher == null) return;
        watcher.EventRecordWritten -= Notice;
        try { watcher.Dispose(); } catch (EventLogException) { }
        watcher = null;
    }
}
