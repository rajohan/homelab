using System;
using System.Collections.Generic;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

// WebView2 owns the popup and its mouse/keyboard capture, including when the
// page is a child of the dashboard in a separate process.
internal sealed class BrowserContextMenu
{
    private static readonly HashSet<string> Editing = new HashSet<string>(StringComparer.Ordinal) {
        "undo","redo","cut","copy","paste","pasteAsPlainText","selectAll","copyLinkLocation","copyLinkAddress","copyImage","copyImageLocation"
    };
    private readonly Dictionary<string,CoreWebView2ContextMenuItem> commands=new Dictionary<string,CoreWebView2ContextMenuItem>();
    private Action<string> select;

    private CoreWebView2ContextMenuItem Item(CoreWebView2Environment environment,string name,string label)
    {
        CoreWebView2ContextMenuItem item;
        if(!commands.TryGetValue(name,out item)) {
            item=environment.CreateContextMenuItem(label??String.Empty,null,label==null ? CoreWebView2ContextMenuItemKind.Separator : CoreWebView2ContextMenuItemKind.Command);
            if(label!=null) item.CustomItemSelected+=delegate {var choose=select; if(choose!=null) choose(name);};
            commands.Add(name,item);
        }
        return item;
    }

    internal void Show(WebView2 view, CoreWebView2ContextMenuRequestedEventArgs args, Func<bool> allowed, Action<string,string> command)
    {
        Close();
        args.Handled=true;
        if(!allowed()) return;
        var core=view.CoreWebView2;
        var items=args.MenuItems;
        try {
            for(int i=items.Count-1;i>=0;i--) {
                var item=items[i];
                if(item.Kind!=CoreWebView2ContextMenuItemKind.Command || !Editing.Contains(item.Name)) items.RemoveAt(i);
            }
            var target=args.ContextMenuTarget;
            string url=target.HasLinkUri ? target.LinkUri : null;
            if(url!=null && url.Length<=2048 && BrowserRuntime.Website(url)) items.Insert(0,Item(core.Environment,"open","Open link in new tab"));
            if(items.Count>0) items.Add(Item(core.Environment,"beforeNavigation",null));
            var back=Item(core.Environment,"back","Back"); back.IsEnabled=core.CanGoBack; items.Add(back);
            var forward=Item(core.Environment,"forward","Forward"); forward.IsEnabled=core.CanGoForward; items.Add(forward);
            items.Add(Item(core.Environment,"reload","Reload"));
            items.Add(Item(core.Environment,"beforeTools",null));
            items.Add(Item(core.Environment,"devtools","Developer tools"));
            select=delegate(string action) {
                if(allowed()) command(action,action=="open" ? url : null);
            };
            args.Handled=false;
        } catch(System.Runtime.InteropServices.COMException) { Close(); }
        catch(InvalidOperationException) { Close(); }
    }

    internal void Close() { select=null; }
}
