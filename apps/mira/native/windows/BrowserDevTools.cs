using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading.Tasks;
using Microsoft.Web.WebView2.Core;

// Track only native windows created by our isolated browser process during an explicit human request.
internal sealed class BrowserDevTools
{
    private int browserProcess;
    private CoreWebView2 inspected;
    private readonly HashSet<IntPtr> owned = new HashSet<IntPtr>();
    private delegate bool WindowVisitor(IntPtr h, IntPtr state);
    [DllImport("user32.dll")] private static extern bool EnumWindows(WindowVisitor callback, IntPtr state);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr h, out int process);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr h,StringBuilder text,int limit);
    [DllImport("user32.dll", SetLastError=true)] private static extern bool PostMessage(IntPtr h,uint message,IntPtr w,IntPtr l);
    private bool BrowserToolWindow(IntPtr h)
    {
        int pid;
        if (GetWindowThreadProcessId(h,out pid) == 0 || pid != browserProcess) return false;
        var name = new StringBuilder(128);
        return GetClassName(h,name,128) != 0 && name.ToString() == "Chrome_WidgetWin_1";
    }
    private HashSet<IntPtr> VisibleWindows()
    {
        var found = new HashSet<IntPtr>();
        EnumWindows((h,state) => {
            if (BrowserToolWindow(h) && IsWindowVisible(h)) found.Add(h);
            return true;
        },IntPtr.Zero);
        return found;
    }
    internal async Task Toggle(CoreWebView2 core)
    {
        int pid = checked((int)core.BrowserProcessId);
        if (browserProcess != 0 && browserProcess != pid) throw new InvalidOperationException();
        browserProcess = pid;
        bool togglingClosed = inspected == core && owned.Any(h => BrowserToolWindow(h) && IsWindowVisible(h));
        await Close();
        if (togglingClosed) return;
        var previous = VisibleWindows();
        core.Settings.AreDevToolsEnabled = true;
        try {
            core.OpenDevToolsWindow();
            var wait = Stopwatch.StartNew();
            while (wait.ElapsedMilliseconds < 3500) {
                var windows = VisibleWindows();
                windows.ExceptWith(previous);
                if (windows.Count > 1) throw new InvalidOperationException();
                if (windows.Count == 1) { owned.UnionWith(windows); inspected = core; return; }
                await Task.Delay(40);
            }
            throw new InvalidOperationException("The isolated DevTools window was not confirmed.");
        } finally { core.Settings.AreDevToolsEnabled = false; }
    }
    internal async Task Close()
    {
        foreach (var h in owned)
            if (BrowserToolWindow(h)) PostMessage(h,0x0010,IntPtr.Zero,IntPtr.Zero);
        var wait = Stopwatch.StartNew();
        while (owned.Count != 0) {
            owned.RemoveWhere(h => !BrowserToolWindow(h));
            if (owned.Count == 0) break;
            if (wait.ElapsedMilliseconds > 2000) throw new InvalidOperationException("DevTools is still open.");
            await Task.Delay(40);
        }
        inspected = null;
    }
}
