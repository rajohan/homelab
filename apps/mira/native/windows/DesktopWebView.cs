using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

// Render the real server UI; no duplicated React bundle or local application server.
internal sealed class DesktopWebView : UserControl
{
    private readonly string profile;
    private readonly Func<Dictionary<string,object>, IEnumerable<string>> message;
    private readonly Action<string> external;
    private readonly Guid? challenge;
    internal event Action VerificationFinished;
    internal event Action<Rectangle> VerificationBounds;
    private string VerificationUrl { get { return DesktopBridge.Dashboard+"/browser-verification/"+challenge; } }
    private WebView2 view;
    private readonly DesktopStateView fallback = new DesktopStateView(true);
    private readonly Button retry, runtime;
    private bool loading;
    private readonly DesktopBrowserSurface browser;
    internal bool BrowserAttached { get { return browser.Attached; } }

    internal DesktopWebView(string directory, Func<Dictionary<string,object>, IEnumerable<string>> receive, Action<string> openExternal = null, Guid? verification=null)
    {
        profile = Path.Combine(directory, "WebView2"); message = receive; external = openExternal ?? LaunchExternal;
        challenge=verification;
        Dock = DockStyle.Fill; BackColor = MiraWindow.Canvas;
        ForeColor = MiraWindow.TextColor; Font = new Font("Segoe UI", 11);
        runtime = fallback.ActionButton("Get WebView2", false, delegate { OpenExternal("https://developer.microsoft.com/microsoft-edge/webview2/#download-section"); });
        retry = fallback.ActionButton("Try again", true, async delegate { await Open(); });
        retry.Visible = runtime.Visible = false;
        fallback.Present("Opening Homelab", "Connecting to your dashboard…", DesktopGlyph.Open);
        Controls.Add(fallback);
        browser=new DesktopBrowserSurface(this);
        browser.Changed+=delegate(string operation) {
            if(!IsDisposed && !challenge.HasValue && view!=null && view.CoreWebView2!=null && DesktopBridge.SameOrigin(view.CoreWebView2.Source,DesktopBridge.Dashboard))
                view.CoreWebView2.PostWebMessageAsJson("{\"type\":\"mira-native-browser\",\"protocol\":1,\"action\":\""+operation+"\"}");
        };
    }
    internal async Task Open()
    {
        if (loading || IsDisposed) return;
        browser.Close();
        loading = true; retry.Visible = runtime.Visible = false;
        fallback.Visible = true; fallback.BringToFront();
        fallback.Present("Opening Homelab", "Connecting to your dashboard…", DesktopGlyph.Open);
        try {
            if (view != null) { Controls.Remove(view); view.Dispose(); view = null; }
            for (var parent = new DirectoryInfo(profile); parent != null; parent = parent.Parent)
                if (parent.Exists && (parent.Attributes & FileAttributes.ReparsePoint) != 0) throw new IOException();
            var environment = await CoreWebView2Environment.CreateAsync(null, profile);
            if (IsDisposed) return;
            view = new WebView2 { Dock = DockStyle.Fill, DefaultBackgroundColor = BackColor };
            Controls.Add(view);
            if (challenge.HasValue) {
                var options = environment.CreateCoreWebView2ControllerOptions();
                options.ProfileName = "BrowserVerification";
                options.IsInPrivateModeEnabled = true;
                await view.EnsureCoreWebView2Async(environment, options);
            } else await view.EnsureCoreWebView2Async(environment);
            if (IsDisposed) return;
            Configure(view.CoreWebView2);
            view.CoreWebView2.Navigate(challenge.HasValue?VerificationUrl:DesktopBridge.Dashboard+"/mira");
        } catch (WebView2RuntimeNotFoundException) {
            Unavailable("Install WebView2 to open Homelab", "Homelab uses Microsoft Edge WebView2 to display your dashboard. Install the runtime, then try again.", DesktopGlyph.Open, true);
        } catch { Unavailable("Homelab couldn’t open", "Check the Windows app installation, then try again.", DesktopGlyph.Info); }
        finally { loading = false; }
    }
    private void Unavailable(string title, string description, DesktopGlyph icon, bool showRuntime = false)
    {
        if (IsDisposed) return;
        if (view != null) view.Visible = false;
        fallback.Visible = true; runtime.Visible = showRuntime; retry.Visible = true;
        fallback.Present(title, description, icon); fallback.BringToFront();
    }
    // Also exercised by the native fixture against virtual, synthetic HTTPS pages.
    internal void Configure(CoreWebView2 core)
    {
        core.Settings.AreHostObjectsAllowed = false;
        core.Settings.AreDevToolsEnabled = false;
        core.Settings.IsPasswordAutosaveEnabled = false;
        core.Settings.IsGeneralAutofillEnabled = false;
        core.AddWebResourceRequestedFilter("*", CoreWebView2WebResourceContext.Document);
        core.WebResourceRequested += delegate(object sender, CoreWebView2WebResourceRequestedEventArgs args) {
            if (args.ResourceContext == CoreWebView2WebResourceContext.Document && !DesktopBridge.ApplicationUrl(args.Request.Uri))
                args.Response = core.Environment.CreateWebResourceResponse(null, 403, "Forbidden", "Content-Type: text/plain");
        };
        core.NavigationStarting += delegate(object sender, CoreWebView2NavigationStartingEventArgs args) {
            browser.Close();
            if (DesktopBridge.ApplicationUrl(args.Uri)) return;
            args.Cancel = true;
            if (args.IsUserInitiated && !args.IsRedirected && DesktopBridge.ExternalUrl(args.Uri)) OpenExternal(args.Uri);
        };
        core.SourceChanged+=delegate { browser.Close(); };
        core.FrameNavigationStarting += delegate(object sender, CoreWebView2NavigationStartingEventArgs args) {
            if (!DesktopBridge.ApplicationUrl(args.Uri) && args.Uri != "about:blank") args.Cancel = true;
        };
        core.NewWindowRequested += delegate(object sender, CoreWebView2NewWindowRequestedEventArgs args) {
            args.Handled = true;
            if (!args.IsUserInitiated) return;
            if (DesktopBridge.ApplicationUrl(args.Uri)) core.Navigate(args.Uri);
            else if (DesktopBridge.ExternalUrl(args.Uri)) OpenExternal(args.Uri);
        };
        if(challenge.HasValue) core.DownloadStarting+=delegate(object sender,CoreWebView2DownloadStartingEventArgs args){args.Cancel=true;};
        core.PermissionRequested += delegate(object sender, CoreWebView2PermissionRequestedEventArgs args) {
            if (!DesktopBridge.ApplicationUrl(args.Uri)) args.State = CoreWebView2PermissionState.Deny;
        };
        core.WebMessageReceived += delegate(object sender, CoreWebView2WebMessageReceivedEventArgs args) {
            try {
                if (!DesktopBridge.SameOrigin(args.Source, DesktopBridge.Dashboard) || !DesktopBridge.SameOrigin(core.Source, DesktopBridge.Dashboard)) return;
                string source = args.Source, json = args.WebMessageAsJson;
                if (json.Length > 4096) return;
                if(challenge.HasValue) {
                    if(source!=VerificationUrl || core.Source!=VerificationUrl)return;
                    if(json=="\"browser-verification-closed:"+challenge+"\"")
                        BeginInvoke((Action)delegate {if(!IsDisposed && core.Source==VerificationUrl && VerificationFinished!=null)VerificationFinished();});
                    else if(VerificationBounds!=null) {
                        // Edge reports physical pixels relative to this WebView. Only this challenge's
                        // first-party document can clip its own child; it cannot move the parent window.
                        var bounds=new System.Web.Script.Serialization.JavaScriptSerializer().Deserialize<int[]>(json);
                        if(bounds!=null && bounds.Length==4 && bounds[0]>=0 && bounds[1]>=0 &&
                            bounds[2]>0 && bounds[2]<=32768 && bounds[3]>0 && bounds[3]<=32768)
                            VerificationBounds(new Rectangle(bounds[0],bounds[1],bounds[2],bounds[3]));
                    }
                    return;
                }
                // Native confirmation must run after the WebView event returns, never in its callback stack.
                SynchronizationContext.Current.Post(async delegate {
                    try {
                        if (IsDisposed || !DesktopBridge.SameOrigin(core.Source, DesktopBridge.Dashboard)) return;
                        var request=DesktopBridge.Read(source,core.Source,json);
                        if(DesktopBrowserSurface.IsAction(request["action"] as string)) {
                            if(view==null || view.CoreWebView2!=core) return;
                            try { await browser.Update(view,request); }
                            catch(Exception) { browser.CloseClaim(Guid.ParseExact((string)request["ticket"],"D")); }
                            if(IsDisposed || view==null || view.CoreWebView2!=core || !DesktopBridge.SameOrigin(core.Source,DesktopBridge.Dashboard)) return;
                        }
                        foreach (string reply in message(request)) {
                            if (!DesktopBridge.SameOrigin(core.Source, DesktopBridge.Dashboard)) return;
                            core.PostWebMessageAsJson(reply);
                        }
                    } catch { /* Navigated/disposed views cannot receive a stale reply. */ }
                }, null);
            } catch { /* Invalid messages never reach operations or diagnostics. */ }
        };
        core.NavigationCompleted += delegate(object sender, CoreWebView2NavigationCompletedEventArgs args) {
            if (args.IsSuccess && args.HttpStatusCode < 500) { fallback.Visible = false; if (view != null) { view.Visible = true; view.BringToFront(); browser.RestoreZOrder(); } }
            else if (args.WebErrorStatus != CoreWebView2WebErrorStatus.OperationCanceled) {
                Unavailable("Can’t reach Homelab", "Connect this PC to your home network or Meshnet, then try again.", DesktopGlyph.Offline);
            }
        };
        core.ProcessFailed += delegate {
            browser.Close();
            Unavailable("The app view stopped", "Your work continues on the server. Reopen the dashboard to reconnect.", DesktopGlyph.Open);
        };
    }
    internal string Source { get { return view == null || view.CoreWebView2 == null ? "" : view.CoreWebView2.Source; } }
    internal void CancelVerification()
    {
        if(challenge.HasValue && Source==VerificationUrl)
            view.CoreWebView2.PostWebMessageAsString("cancel-browser-verification:"+challenge);
    }
    internal void Settings()
    {
        if (view != null && view.CoreWebView2 != null) view.CoreWebView2.Navigate(DesktopBridge.Dashboard + "/settings");
    }
    protected override void Dispose(bool disposing)
    {
        if(disposing && browser!=null) browser.Dispose();
        base.Dispose(disposing);
    }
    private void OpenExternal(string url)
    {
        if (!DesktopBridge.ExternalUrl(url)) return;
        external(url);
    }
    private static void LaunchExternal(string url)
    {
        try { Process.Start(new ProcessStartInfo(url) { UseShellExecute = true }); } catch { }
    }
}
