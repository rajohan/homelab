using System;
using System.IO;
using Microsoft.Web.WebView2.Core;

// The only responses available to this trusted WebView are immutable resources in its executable.
internal static class PackagedDesktopPage
{
    internal static void Configure(CoreWebView2 core,string origin,string stylesheet)
    {
        var env=core.Environment;
        var page=origin+"/index.html";
        core.Settings.AreHostObjectsAllowed=false;
        core.Settings.AreDevToolsEnabled=false;
        core.Settings.AreDefaultContextMenusEnabled=false;
        core.Settings.AreDefaultScriptDialogsEnabled=false;
        core.Settings.AreBrowserAcceleratorKeysEnabled=false;
        core.Settings.IsZoomControlEnabled=false;
        core.AddWebResourceRequestedFilter("*",CoreWebView2WebResourceContext.All);
        core.WebResourceRequested+=delegate(object sender,CoreWebView2WebResourceRequestedEventArgs e) {
            var url=e.Request.Uri;
            string file=url==page ? "index.html" : url==origin+"/main.js" ? "main.js" : url==origin+"/"+stylesheet ? stylesheet : null;
            Stream data=file==null || e.Request.Method!="GET" ? null : typeof(PackagedDesktopPage).Assembly.GetManifestResourceStream(file);
            string type=file=="index.html" ? "text/html" : file=="main.js" ? "text/javascript" : "text/css";
            e.Response=env.CreateWebResourceResponse(data,data==null?403:200,data==null?"Forbidden":"OK",
                "Content-Type: "+type+"; charset=utf-8\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'");
        };
        core.NavigationStarting+=delegate(object sender,CoreWebView2NavigationStartingEventArgs e) { e.Cancel=e.Uri!=page; };
        core.FrameNavigationStarting+=delegate(object sender,CoreWebView2NavigationStartingEventArgs e) { e.Cancel=true; };
        core.NewWindowRequested+=delegate(object sender,CoreWebView2NewWindowRequestedEventArgs e) { e.Handled=true; };
        core.PermissionRequested+=delegate(object sender,CoreWebView2PermissionRequestedEventArgs e) { e.State=CoreWebView2PermissionState.Deny; };
    }
}
