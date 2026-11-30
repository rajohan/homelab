using System;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;
using Data = System.Collections.Generic.Dictionary<string,object>;

// This WebView belongs to the window chrome. Website WebViews have no native channel.
internal sealed class BrowserChrome : WebView2
{
    private const string Origin="https://homelab-browser-chrome.invalid";
    private const string Page=Origin+"/index.html";
    private readonly TaskCompletionSource<bool> ready=new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
    private Task opening;
    private string rendered;
    private int cssHeight=92;
    internal event Action<Data> Command;

    internal BrowserChrome()
    {
        Dock=DockStyle.Top;
        Name="Browser navigation";
        Visible=false;
        DefaultBackgroundColor=MiraWindow.Surface;
        AllowExternalDrop=false;
        Measure();
    }
    internal Task Open(CoreWebView2Environment env)
    {
        if (opening==null) opening=Initialize(env);
        return opening;
    }
    internal void Measure() { Height=(int)Math.Ceiling(cssHeight*DeviceDpi/96.0); }
    internal void Render(object state)
    {
        if (!ready.Task.IsCompleted || !Visible || CoreWebView2==null) return;
        string json=BrowserProtocol.Json.Serialize(state);
        if (json==rendered) return;
        CoreWebView2.PostWebMessageAsJson(json);
        rendered=json;
    }
    private async Task Initialize(CoreWebView2Environment env)
    {
        var options=env.CreateCoreWebView2ControllerOptions();
        options.ProfileName="HomelabBrowserControls";
        options.IsInPrivateModeEnabled=true;
        await EnsureCoreWebView2Async(env,options);
        var core=CoreWebView2;
        PackagedDesktopPage.Configure(core,Origin,"chrome.css");
        core.WebMessageReceived+=delegate(object sender,CoreWebView2WebMessageReceivedEventArgs e) {
            if (IsDisposed || core.Source!=Page || e.Source!=Page) return;
            var json=e.WebMessageAsJson;
            if (json.Length>16500) return;
            var data=BrowserProtocol.Map(BrowserProtocol.Json.DeserializeObject(json));
            if (data.ContainsKey("ready")) { ready.TrySetResult(true); return; }
            if (data.ContainsKey("height")) {
                cssHeight=BrowserProtocol.Int(data,"height",1,240);
                Measure(); return;
            }
            if (data.ContainsKey("command") && Visible && Command!=null)
                Command(BrowserProtocol.Map(data["command"]));
        };
        core.Navigate(Page);
        if (await Task.WhenAny(ready.Task,Task.Delay(8000))!=ready.Task)
            throw new TimeoutException("Browser navigation did not start.");
    }
}
