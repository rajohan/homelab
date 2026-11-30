using System;
using System.Drawing;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Web.WebView2.WinForms;
using Data = System.Collections.Generic.Dictionary<string,object>;

internal sealed class BrowserViewport
{
    internal static readonly BrowserViewport Automatic=new BrowserViewport("auto",0,0);
    private readonly string mode;
    internal readonly int Width,Height;
    internal bool Mobile { get { return mode=="mobile"; } }
    internal bool FollowsPanel { get { return mode=="panel"; } }
    internal object Value { get { return this==Automatic ? (object)new {mode} : new {mode,width=Width,height=Height}; } }

    private BrowserViewport(string type,int width,int height) { mode=type;Width=width;Height=height; }
    internal bool Same(BrowserViewport other) { return other!=null && mode==other.mode && Width==other.Width && Height==other.Height; }
    internal static BrowserViewport Match(Size pixels,int dpi,double zoom)
    {
        double physicalPixelsPerCssPixel=dpi*zoom/96.0;
        int width=Math.Max(240,Math.Min(2560,(int)Math.Round(pixels.Width/physicalPixelsPerCssPixel)));
        int height=Math.Max(200,Math.Min(4194304/width,Math.Min(2160,(int)Math.Round(pixels.Height/physicalPixelsPerCssPixel))));
        return new BrowserViewport("panel",width,height);
    }
    internal static BrowserViewport Read(Data parameters)
    {
        var mode=BrowserProtocol.Str(parameters,"mode",7);
        if(mode=="auto" && parameters.Count==1) return Automatic;
        if((mode!="mobile" && mode!="desktop" && mode!="panel") || parameters.Count!=3) throw new InvalidDataException();
        int width=BrowserProtocol.Int(parameters,"width",240,2560),height=BrowserProtocol.Int(parameters,"height",200,2160);
        if(width*height>4194304) throw new InvalidDataException();
        return new BrowserViewport(mode,width,height);
    }

    // Each page owns its CDP metrics. Coalesce host-window resize events: only the
    // latest geometry is applied after an in-flight compositor change completes.
    internal sealed class Page
    {
        private readonly WebView2 view;
        private BrowserViewport desired=Automatic,applied=Automatic;
        private double desiredScale=1,appliedScale=1;
        private bool desiredLocalTouch,appliedLocalTouch;
        private TaskCompletionSource<bool> updating;
        internal double InputScale { get { return appliedScale; } }
        internal bool UsesTouch { get { return applied!=null && applied.Mobile; } }
        internal Page(WebView2 web) { view=web; }

        internal Task Layout(BrowserViewport choice,Size area,bool native,bool panelOwnedHere)
        {
            if(view.IsDisposed || view.CoreWebView2==null) return Task.FromResult(true);
            // A directly hosted page already gets its viewport from its HWND. Leaving
            // streamed metrics installed here scales yesterday’s frame into a new window.
            if(native && panelOwnedHere && choice.FollowsPanel) choice=Automatic;
            double scale=1;
            if(choice==Automatic) {
                if(view.Dock!=DockStyle.Fill) view.Dock=DockStyle.Fill;
            } else {
if(native && panelOwnedHere && area.Width>0 && area.Height>0)
                    scale=Math.Min(1,Math.Min((double)area.Width/choice.Width,(double)area.Height/choice.Height));
                int width=Math.Max(1,(int)Math.Round(choice.Width*scale)),height=Math.Max(1,(int)Math.Round(choice.Height*scale));
                if(view.Dock!=DockStyle.None) view.Dock=DockStyle.None;
                view.SetBounds(Math.Max(0,(area.Width-width)/2),Math.Max(0,(area.Height-height)/2),width,height);
            }
            desired=choice; desiredScale=scale; desiredLocalTouch=native && choice.Mobile;
            if(updating!=null)return updating.Task;
            if(choice.Same(applied) && appliedScale==scale && desiredLocalTouch==appliedLocalTouch)return Task.FromResult(true);
            var signal=new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            updating=signal; Apply(signal); return signal.Task;
        }
        private Task Call(string method,object data)
        {
            return view.CoreWebView2.CallDevToolsProtocolMethodAsync(method,BrowserProtocol.Json.Serialize(data));
        }
        private async void Apply(TaskCompletionSource<bool> signal)
        {
            try {
                while(!desired.Same(applied) || desiredScale!=appliedScale || desiredLocalTouch!=appliedLocalTouch) {
                    var choice=desired;double scale=desiredScale;bool localTouch=desiredLocalTouch;
                    if(choice==Automatic) await Call("Emulation.clearDeviceMetricsOverride",new {});
                    else await Call("Emulation.setDeviceMetricsOverride",new {
                        width=choice.Width,height=choice.Height,deviceScaleFactor=1,mobile=choice.Mobile,
                        // The HWND owns the compositor surface. Emulate the logical page only.
                        screenWidth=choice.Width,screenHeight=choice.Height,scale,dontSetVisibleSize=true
                    });
                    if(applied==null || choice.Mobile!=applied.Mobile) {
                        if(choice.Mobile) await Call("Emulation.setTouchEmulationEnabled",new {enabled=true,maxTouchPoints=1});
                        else await Call("Emulation.setTouchEmulationEnabled",new {enabled=false});
                    }
                    if(applied==null || localTouch!=appliedLocalTouch)
                        await Call("Emulation.setEmitTouchEventsForMouse",new {enabled=localTouch,configuration=localTouch?"mobile":"desktop"});
                    applied=choice;appliedScale=scale;appliedLocalTouch=localTouch;
                }
                updating=null;signal.TrySetResult(true);
            } catch(Exception e) {
                applied=null;updating=null;signal.TrySetException(e);
            }
        }
    }
}
