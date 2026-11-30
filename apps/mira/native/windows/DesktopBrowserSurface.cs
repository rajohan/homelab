using System;
using System.Collections;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Microsoft.Web.WebView2.WinForms;

// This panel is a sibling of the trusted dashboard WebView. Its geometry is
// confined to the dashboard's visible browser viewport in device pixels.
internal sealed class DesktopBrowserSurface : IDisposable
{
    private readonly Panel slot=new Panel {Visible=false,TabStop=false};
    private NamedPipeClientStream channel;
    private Guid ticket;
    private bool connected, shouldShow;
    private int appliedZoom,requestedZoom;
    private Size appliedSize;
    private Form hostForm;
    private int layoutVersion;
    private readonly System.Threading.SemaphoreSlim writes=new System.Threading.SemaphoreSlim(1,1);
    [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] private static extern IntPtr GetActiveWindow();
    [DllImport("user32.dll")] private static extern bool AllowSetForegroundWindow(int processId);
    internal bool Attached { get { return connected; } }
    internal event Action<string> Changed;
    internal void RestoreZOrder() { if(connected && shouldShow && slot.Visible) slot.BringToFront(); }
    private void Notify(string operation) { if(Changed!=null) Changed(operation); }

    internal DesktopBrowserSurface(Control owner)
    {
        owner.Controls.Add(slot);
        owner.VisibleChanged+=delegate { if(!owner.Visible) Close(); else Notify("presentationChanged"); };
    }
    internal static bool IsAction(string action)
    {
        return action=="embedBrowser" || action=="positionBrowser" || action=="hideBrowser" || action=="allowBrowserForeground";
    }
    internal static void Validate(Dictionary<string,object> data)
    {
        string action=data["action"] as string;
        Guid id;
        if(!data.ContainsKey("ticket") || !Guid.TryParseExact(data["ticket"] as string,"D",out id)) throw new InvalidDataException();
        int fields=5;
        if(action=="embedBrowser" || action=="positionBrowser") {
            foreach(var key in new[]{"x","y","width","height"}) {
                object v;
                if(!data.TryGetValue(key,out v) || !(v is int) || (int)v<0 || (int)v>32768) throw new InvalidDataException();
            }
            fields+=4;
            if(data.ContainsKey("menuEdges")) {
                var edges=data["menuEdges"] as IList;
                if(edges==null || edges.Count==0 || edges.Count>32 || edges.Count%4!=0) throw new InvalidDataException();
                foreach(var edge in edges) if(!(edge is int) || (int)edge<0 || (int)edge>32768) throw new InvalidDataException();
                fields++;
            }
            if(data.ContainsKey("zoom")) {
                // Zoom is a WebView presentation preference, scoped to this selected page.
                var z=data["zoom"];
                if(!(z is int) && !(z is decimal) && !(z is double)) throw new InvalidDataException();
                var scale=Convert.ToDouble(z);
                if(!(scale>=1 && scale<=3)) throw new InvalidDataException();
                fields++;
            }
        }
        if(data.Count!=fields) throw new InvalidDataException();
    }
    private static readonly int[] Square={0,0,0,0};
    private static async Task<Tuple<Rectangle,int[]>> Geometry(WebView2 view,Dictionary<string,object> data)
    {
        var css=new Rectangle((int)data["x"],(int)data["y"],(int)data["width"],(int)data["height"]);
        if(css.Width==0 || css.Height==0) return Tuple.Create(Rectangle.Empty,Square);
        // Validate against the dedicated DOM slot, independent of the requested rectangle.
        // For dialogs/menus over the page, the JS host also clears the surface immediately.
        string result=await view.CoreWebView2.ExecuteScriptAsync(
            "(()=>{const e=document.querySelector('[data-mira-native-browser-surface]');if(!e||document.hidden||Array.from(document.querySelectorAll('[aria-modal=true],dialog[open]')).some(n=>n.checkVisibility()&&n.getBoundingClientRect().width&&n.getBoundingClientRect().height))return null;"+
            "const r=e.getBoundingClientRect(),x=Math.ceil(Math.max(0,r.left)),y=Math.ceil(Math.max(0,r.top)),right=Math.floor(Math.min(innerWidth,r.right)),bottom=Math.floor(Math.min(innerHeight,r.bottom));"+
            "const radii=[0,0,0,0],px=n=>parseFloat(n)||0;for(let a=e;a;a=a.parentElement){const s=getComputedStyle(a);if(s.overflowX==='visible'&&s.overflowY==='visible')continue;"+
            "const b=a.getBoundingClientRect();const l=Math.abs(x-b.left-px(s.borderLeftWidth))<=1,t=Math.abs(y-b.top-px(s.borderTopWidth))<=1,"+
            "rr=Math.abs(right-b.right+px(s.borderRightWidth))<=1,bb=Math.abs(bottom-b.bottom+px(s.borderBottomWidth))<=1;"+
            "[l&&t&&px(s.borderTopLeftRadius),rr&&t&&px(s.borderTopRightRadius),rr&&bb&&px(s.borderBottomRightRadius),l&&bb&&px(s.borderBottomLeftRadius)]"+
            ".forEach((n,i)=>radii[i]=Math.max(radii[i],Math.ceil(n)));}return [x,y,right,bottom,...radii]})()");
        var box=new JavaScriptSerializer().Deserialize<int[]>(result);
        if(box==null || box.Length!=8) return Tuple.Create(Rectangle.Empty,Square);
        css.Intersect(Rectangle.FromLTRB(box[0],box[1],box[2],box[3]));
        if(css.Width<=0 || css.Height<=0) return Tuple.Create(Rectangle.Empty,Square);
        var factor=view.ZoomFactor*view.DeviceDpi/96.0;
        var rect=Rectangle.FromLTRB((int)Math.Ceiling(css.Left*factor),(int)Math.Ceiling(css.Top*factor),
                                    (int)Math.Floor(css.Right*factor),(int)Math.Floor(css.Bottom*factor));
        rect.Intersect(view.ClientRectangle);
        var radii=new int[4];
        for(int i=0;i<4;i++) radii[i]=(int)Math.Min(Math.Max(0,Math.Round(box[4+i]*factor)),Math.Min(rect.Width,rect.Height)/2);
        return Tuple.Create(rect,radii);
    }
    private void Clip(int[] radius,IList edges,double factor)
    {
        // The sibling WebView is a real child HWND and therefore needs the same
        // corner clipping as the dashboard panel behind it.
        var before=slot.Region;
        Region region=null;
        if(Array.TrueForAll(radius,r=>r==0)) {
            if(edges!=null) region=new Region(slot.ClientRectangle);
        }
        else using(var outline=new GraphicsPath()) {
            int w=slot.Width,h=slot.Height;
            var corners=new[]{new Point(0,0),new Point(w,0),new Point(w,h),new Point(0,h)};
            for(int i=0;i<4;i++) {
                int diameter=2*radius[i];
                var corner=corners[i];
                if(diameter==0) outline.AddLine(corner,corner);
                else outline.AddArc(corner.X==0?0:w-diameter,corner.Y==0?0:h-diameter,diameter,diameter,180+i*90,90);
            }
            outline.CloseFigure();
            region=new Region(outline);
        }
        // Menus belong to the dashboard WebView behind this HWND. Exclude only
        // their overlap so the rest of the live document keeps painting in place.
        if(edges!=null) for(int i=0;i<edges.Count;i+=4) {
            var hole=Rectangle.FromLTRB(
                (int)Math.Floor((int)edges[i]*factor)-slot.Left,(int)Math.Floor((int)edges[i+1]*factor)-slot.Top,
                (int)Math.Ceiling((int)edges[i+2]*factor)-slot.Left,(int)Math.Ceiling((int)edges[i+3]*factor)-slot.Top);
            if(hole.Width>0 && hole.Height>0) region.Exclude(hole);
        }
        slot.Region=region;
        if(before!=null) before.Dispose();
    }
    internal async Task Update(WebView2 view,Dictionary<string,object> data)
    {
        var action=(string)data["action"];
        var claim=Guid.ParseExact((string)data["ticket"],"D");
        if(action=="hideBrowser") { if(ticket==claim) Close(); return; }
        if(action=="allowBrowserForeground") {
            // This is an explicit click in the local dashboard. Only that actual
            // foreground window may delegate activation to its authenticated worker.
            if(connected && ticket==claim && channel!=null && view.Visible && view.IsHandleCreated &&
                BrowserSurfacePipe.Root(view.Handle)==GetForegroundWindow())
                AllowSetForegroundWindow(BrowserSurfacePipe.VerifyPeer(channel,false));
            return;
        }
        if(action=="positionBrowser" && (claim!=ticket || channel==null)) return;
        if(action=="embedBrowser" && channel!=null && ticket!=claim) Close();
        int version=++layoutVersion;
        if((int)data["width"]==0 || (int)data["height"]==0) { shouldShow=false; slot.Hide(); return; }
        var shape=await Geometry(view,data);
        var rect=shape.Item1;
        if(version!=layoutVersion || !DesktopBridge.SameOrigin(view.CoreWebView2.Source,DesktopBridge.Dashboard)) return;
        shouldShow=rect.Width>0 && rect.Height>0;
        if(!shouldShow) { slot.Hide(); return; }
        slot.Bounds=rect;
        Clip(shape.Item2,data.ContainsKey("menuEdges")?(IList)data["menuEdges"]:null,view.ZoomFactor*view.DeviceDpi/96.0);
        requestedZoom=data.ContainsKey("zoom") ? (int)Math.Round(100*Convert.ToDouble(data["zoom"])) : 0;
        if(channel!=null) {
            if(connected) await PublishLayout(channel);
            return;
        }
        if(action!="embedBrowser") return;
        var pipe=new NamedPipeClientStream(".",BrowserSurfacePipe.Name(claim),PipeDirection.InOut,PipeOptions.Asynchronous,TokenImpersonationLevel.Identification);
        channel=pipe; ticket=claim;
        using(var timeout=new Timer{Interval=4500}) {
            timeout.Tick+=delegate { if(channel==pipe && !connected) Close(); }; timeout.Start();
            try {
                await pipe.ConnectAsync(3000);
                if(channel!=pipe) return;
                BrowserSurfacePipe.VerifyPeer(pipe,false);
                BrowserSurfacePipe.Mark(slot.Handle,claim);
                var packet=new byte[24];
                Array.Copy(claim.ToByteArray(),packet,16);
                Array.Copy(BitConverter.GetBytes(slot.Handle.ToInt64()),0,packet,16,8);
                await pipe.WriteAsync(packet,0,packet.Length);
                var ack=await BrowserSurfacePipe.Read(pipe,1);
                if(channel!=pipe || ack[0]!=BrowserSurfacePipe.Attached) return;
                // The slot can resize while the remote renderer is being mounted.
                // Publish the most recently validated slot after the handshake.
                appliedSize=Size.Empty;
                connected=true;
                await PublishLayout(pipe);
                if(channel==pipe) {
                    hostForm=slot.FindForm();
                    if(hostForm!=null) hostForm.Activated+=ClaimFocusedPanel;
                    Receive(pipe,view);
                }
            } finally { if(channel==pipe && !connected) Close(); }
        }
    }
    private async void ClaimFocusedPanel(object sender,EventArgs args)
    {
        var pipe=channel;
        if(!connected || pipe==null) return;
        await writes.WaitAsync();
        try {
            // Activated belongs to this actual app window. Check the GUI thread’s active HWND
            // before forwarding the one-shot intent over its authenticated surface channel.
            if(channel==pipe && connected && shouldShow && slot.Visible && hostForm!=null && hostForm.Handle==GetActiveWindow())
                await BrowserSurfacePipe.Send(pipe,BrowserSurfacePipe.ClaimPanel);
        } catch(IOException) { if(channel==pipe) Close(); }
        catch(ObjectDisposedException) { }
        finally { writes.Release(); }
    }
    private async Task PublishLayout(NamedPipeClientStream pipe)
    {
        await writes.WaitAsync();
        try {
            if(channel!=pipe || !connected || !shouldShow || !slot.Parent.Visible) return;
            var size=slot.ClientSize;
            int zoom=requestedZoom;
            if(size!=appliedSize || zoom!=appliedZoom) {
                var bytes=new[]{BrowserSurfacePipe.Layout,(byte)(zoom&255),(byte)(zoom>>8)};
                await pipe.WriteAsync(bytes,0,bytes.Length);
                if(channel!=pipe) return;
                appliedSize=size; appliedZoom=zoom;
            }
            if(shouldShow && slot.Parent.Visible) { slot.Show(); slot.BringToFront(); }
        } catch(IOException) {
            if(channel==pipe) Close();
            throw;
        } finally { writes.Release(); }
    }
    private async void Receive(NamedPipeClientStream pipe,WebView2 view)
    {
        try {
            while(channel==pipe) {
                var next=await BrowserSurfacePipe.Read(pipe,1);
                if(channel!=pipe || !DesktopBridge.SameOrigin(view.Source.AbsoluteUri,DesktopBridge.Dashboard)) break;

                if(next[0]!=BrowserSurfacePipe.FocusAddress) break;
                if(slot.Visible) {
                    view.Focus();
                    view.CoreWebView2.PostWebMessageAsJson("{\"type\":\"mira-native-browser\",\"protocol\":1,\"action\":\"focusAddress\"}");
                }
            }
        } catch(Exception) { } finally { if(channel==pipe) Close(); }
    }
    internal void CloseClaim(Guid claim) { if(claim==ticket) Close(); }
    internal void Close()
    {
        layoutVersion++;
        if(hostForm!=null) { hostForm.Activated-=ClaimFocusedPanel; hostForm=null; }
        bool lost=connected;
        connected=false; shouldShow=false;
        if(!slot.IsDisposed) {
            slot.Hide();
            if(slot.IsHandleCreated && ticket!=Guid.Empty) BrowserSurfacePipe.Unmark(slot.Handle,ticket);
        }
        ticket=Guid.Empty;
        var pipe=channel; channel=null;
        if(pipe!=null) pipe.Dispose();
        if(lost) Notify("presentationChanged");
    }
    public void Dispose() { Close(); }
}
