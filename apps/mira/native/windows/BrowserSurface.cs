using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows.Forms;

// Only the page panel travels. Its tabs, WebView controllers, network policy and
// private profile continue to belong to the original browser worker.
internal sealed class BrowserSurface : IDisposable
{
    private readonly Panel pages;
    private readonly Action failed;
    private readonly Action<double> zoom;
    private readonly Func<Task> prepare;
    private readonly Action beforeRestore,claimPanel;
    private readonly Func<bool> canAttach;
    private readonly Timer watchdog = new Timer {Interval=250};
    private readonly Stopwatch lease = new Stopwatch();
    private NamedPipeServerStream pipe;
    private Guid ticket;
    private string epoch;
    private IntPtr slot, original;
    private int owner;
    internal bool Active { get { return slot!=IntPtr.Zero; } }
    internal string Epoch { get { return Active?epoch:null; } }
    [DllImport("user32.dll",SetLastError=true)]
    private static extern IntPtr SetParent(IntPtr child,IntPtr parent);
    [DllImport("user32.dll")]
    private static extern IntPtr GetParent(IntPtr child);

    internal BrowserSurface(Panel panel,Action fail,Action<double> setZoom,Func<Task> beforeInput,Action restoring,Action claim,Func<bool> allowed)
    {
        pages=panel; failed=fail; zoom=setZoom; prepare=beforeInput; beforeRestore=restoring; claimPanel=claim; canAttach=allowed;
        watchdog.Tick+=delegate { if(Expired) Close(); };
    }
    private bool Expired { get { return lease.ElapsedMilliseconds>=(Active?9000:5000); } }
    internal object Offer(string grant,string previous,bool detached,bool takeover,string tabId,string documentId)
    {
        // Issuing a ticket does not move a detached window. Only its verified local
        // app can claim the ticket and reparent the page in Accept.
        if(detached && !takeover) return new {ticket=previous??Guid.Empty.ToString(),presentation="detached",tabId,documentId};
        if(pipe!=null && Expired) Close();
        if(pipe!=null && epoch!=grant) {
            if(previous!=null) throw new InvalidOperationException();
            Close();
        }
        if(previous!=null) {
            if(pipe==null || ticket.ToString()!=previous || !Active) throw new InvalidOperationException();
            lease.Restart();
        } else {
            if(pipe!=null) throw new InvalidOperationException();
            ticket=Guid.NewGuid();
            pipe=BrowserSurfacePipe.Listen(ticket);
            epoch=grant;
            lease.Restart(); watchdog.Start();
            Accept(pipe,ticket);
        }
        return new {ticket=ticket.ToString(),presentation=Active?"embedded":"available",tabId,documentId};
    }
    private async void Accept(NamedPipeServerStream channel,Guid claim)
    {
        try {
            await channel.WaitForConnectionAsync();
            if(channel!=pipe || Expired) return;
            owner=BrowserSurfacePipe.VerifyPeer(channel,true);
            var bytes=await BrowserSurfacePipe.Read(channel,24);
            if(channel!=pipe || Expired) return;
            var offered=new byte[16]; Array.Copy(bytes,offered,16);
            if(new Guid(offered)!=claim) throw new InvalidDataException();
            var target=new IntPtr(BitConverter.ToInt64(bytes,16));
            var size=BrowserSurfacePipe.CheckPanel(target,pages.Handle,claim,owner);
            if(!canAttach()) throw new InvalidOperationException();
            original=pages.Parent.Handle;
            pages.Dock=DockStyle.None;
            if(SetParent(pages.Handle,target)!=original || GetParent(pages.Handle)!=target) throw new InvalidOperationException();
            slot=target;
            pages.SetBounds(0,0,size.Width,size.Height);
            await prepare();
            if(channel!=pipe || Expired) return;
            lease.Restart();
            await BrowserSurfacePipe.Send(channel,BrowserSurfacePipe.Attached);
            while(channel==pipe) {
                var command=await BrowserSurfacePipe.Read(channel,1);
                if(channel!=pipe) break;
                if(Expired) throw new InvalidDataException();
                if(command[0]==BrowserSurfacePipe.ClaimPanel) { if(canAttach()) claimPanel(); continue; }
                if(command[0]!=BrowserSurfacePipe.Layout) throw new InvalidDataException();
                var scale=BitConverter.ToUInt16(await BrowserSurfacePipe.Read(channel,2),0);
                if(channel!=pipe) break;
                if(scale!=0 && (scale<100 || scale>300)) throw new InvalidDataException();
                size=BrowserSurfacePipe.CheckPanel(slot,pages.Handle,claim,owner);
                if(scale!=0) zoom(scale/100.0);
                pages.SetBounds(0,0,size.Width,size.Height);
            }
        } catch(Exception) { /* The same page can continue through the remote viewer after detaching. */ }
        finally { if(channel==pipe) Close(); }
    }
    internal async void Request(byte operation)
    {
        var channel=pipe;
        if(!Active || channel==null) return;
        try { await BrowserSurfacePipe.Send(channel,operation); }
        catch(Exception) { if(pipe==channel) Close(); }
    }
    internal void Close()
    {
        watchdog.Stop();
        var channel=pipe;
        pipe=null; epoch=null; slot=IntPtr.Zero;
        bool recovered=true;
        if(original!=IntPtr.Zero) {
            beforeRestore();
            var parent=original;
            original=IntPtr.Zero;
            try {
                if(!pages.IsHandleCreated) recovered=false;
                else {
                    if(GetParent(pages.Handle)!=parent) SetParent(pages.Handle,parent);
                    recovered=GetParent(pages.Handle)==parent;
                    pages.Dock=DockStyle.Fill;
                }
            } catch(InvalidOperationException) { recovered=false; }
        }
        if(channel!=null) channel.Dispose();
        if(!recovered) failed();
    }
    public void Dispose() { Close(); watchdog.Dispose(); }
}
