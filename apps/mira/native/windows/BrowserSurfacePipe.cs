using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Cryptography;
using System.Security.Principal;
using System.Threading.Tasks;
using Microsoft.Win32.SafeHandles;

// The browser session receives its ticket over the authorized viewer protocol. Only
// the two installed, same-session executables exchange a dedicated panel HWND locally.
internal static class BrowserSurfacePipe
{
    internal const byte Attached=1, Layout=2, FocusAddress=3, ClaimPanel=4;
    [DllImport("kernel32.dll",SetLastError=true)]
    private static extern bool GetNamedPipeClientProcessId(SafePipeHandle pipe,out uint id);
    [DllImport("kernel32.dll",SetLastError=true)]
    private static extern bool GetNamedPipeServerProcessId(SafePipeHandle pipe,out uint id);
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window,out uint id);
    [DllImport("user32.dll")]
    private static extern IntPtr GetAncestor(IntPtr window,uint flags);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]
    private static extern IntPtr GetProp(IntPtr window,string name);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]
    private static extern bool SetProp(IntPtr window,string name,IntPtr value);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]
    private static extern IntPtr RemoveProp(IntPtr window,string name);
    [DllImport("user32.dll")]
    private static extern IntPtr GetWindowDpiAwarenessContext(IntPtr hwnd);
    [DllImport("user32.dll")]
    private static extern bool AreDpiAwarenessContextsEqual(IntPtr a,IntPtr b);
    [StructLayout(LayoutKind.Sequential)]
    internal struct Rect { internal int Left,Top,Right,Bottom; }
    [DllImport("user32.dll")]
    private static extern bool GetClientRect(IntPtr hwnd,out Rect rect);
    [DllImport("ntdll.dll")]
    private static extern int NtQueryInformationProcess(IntPtr process, int info, out ProcessBasic result,int length,out int returned);
    [StructLayout(LayoutKind.Sequential)]
    private struct ProcessBasic { internal IntPtr Reserved1,Peb,Reserved2,Reserved3,ProcessId,ParentId; }
    internal static string Name(Guid ticket)
    {
        using(var hash=SHA256.Create())
            return "Homelab.Mira.BrowserSurface."+BitConverter.ToString(hash.ComputeHash(ticket.ToByteArray())).Replace("-","");
    }
    internal static NamedPipeServerStream Listen(Guid ticket)
    {
        var sec=new PipeSecurity();
        sec.SetAccessRuleProtection(true,false);
        sec.AddAccessRule(new PipeAccessRule(new SecurityIdentifier(WellKnownSidType.NetworkSid,null),PipeAccessRights.FullControl,AccessControlType.Deny));
        using(var identity=WindowsIdentity.GetCurrent())
            sec.AddAccessRule(new PipeAccessRule(identity.User,PipeAccessRights.FullControl,AccessControlType.Allow));
        return new NamedPipeServerStream(Name(ticket),PipeDirection.InOut,1,PipeTransmissionMode.Byte,PipeOptions.Asynchronous,64,64,sec);
    }
    private static bool Installed(Process process,string filename)
    {
        using(var self=Process.GetCurrentProcess())
            return process.SessionId==self.SessionId && !process.HasExited &&
                String.Equals(process.MainModule.FileName,Path.Combine(AppDomain.CurrentDomain.BaseDirectory,filename),StringComparison.OrdinalIgnoreCase);
    }
    private static bool InstalledDeviceWorker(Process worker)
    {
        if(!Installed(worker,"mira-device-work.exe")) return false;
        using(var companion=ParentOf(worker)) return Installed(companion,"mira-computer.exe");
    }
    // A verification view may be placed only in its own launching, installed browser.
    // Check the companion as well. An HWND or a challenge ID alone is never sufficient.
    internal static int VerificationParent()
    {
        using(var self=Process.GetCurrentProcess())
        using(var browser=ParentOf(self))
        using(var companion=ParentOf(browser)) {
            if(!Installed(browser,"mira-browser.exe") || !InstalledDeviceWorker(companion))
                throw new InvalidDataException();
            return browser.Id;
        }
    }
    private static Process ParentOf(Process child)
    {
        ProcessBasic info; int length;
        if(NtQueryInformationProcess(child.Handle,0,out info,Marshal.SizeOf(typeof(ProcessBasic)),out length)!=0)
            throw new InvalidDataException();
        var parent=Process.GetProcessById(info.ParentId.ToInt32());
        if(parent.StartTime<=child.StartTime)return parent;
        parent.Dispose(); throw new InvalidDataException();
    }
    internal static int VerifyPeer(PipeStream pipe,bool shell)
    {
        uint id;
        if(!(shell?GetNamedPipeClientProcessId(pipe.SafePipeHandle,out id):GetNamedPipeServerProcessId(pipe.SafePipeHandle,out id)))
            throw new InvalidDataException();
        using(var peer=Process.GetProcessById(checked((int)id))) {
            if(!Installed(peer,shell?"mira-computer-desktop.exe":"mira-browser.exe")) throw new InvalidDataException();
            if(!shell) {
                ProcessBasic info; int size;
                if(NtQueryInformationProcess(peer.Handle,0,out info,Marshal.SizeOf(typeof(ProcessBasic)),out size)!=0) throw new InvalidDataException();
                using(var parent=Process.GetProcessById(info.ParentId.ToInt32()))
                    if(!InstalledDeviceWorker(parent) || parent.StartTime>peer.StartTime) throw new InvalidDataException();
            }
        }
        return (int)id;
    }
    internal static async Task<byte[]> Read(Stream stream,int count)
    {
        var buffer=new byte[count];
        for(int i=0;i<count;) {
            int got=await stream.ReadAsync(buffer,i,count-i);
            if(got==0) throw new EndOfStreamException();
            i+=got;
        }
        return buffer;
    }
    internal static Task Send(Stream stream,byte value) { return stream.WriteAsync(new[]{value},0,1); }
    private static string Marker(Guid ticket) { return "Homelab.BrowserSlot."+ticket.ToString("N"); }
    internal static void Mark(IntPtr hwnd,Guid ticket) {
        if(!SetProp(hwnd,Marker(ticket),new IntPtr(1))) throw new InvalidOperationException();
    }
    internal static void Unmark(IntPtr hwnd,Guid ticket) { RemoveProp(hwnd,Marker(ticket)); }
    internal static IntPtr Root(IntPtr child) { return GetAncestor(child,2); }
    internal static Size CheckPanel(IntPtr hwnd,IntPtr page,Guid ticket,int owner)
    {
        uint pid,topPid; var top=GetAncestor(hwnd,2);
        Rect r;
        if(top==IntPtr.Zero || top==hwnd || GetWindowThreadProcessId(hwnd,out pid)==0 || GetWindowThreadProcessId(top,out topPid)==0 ||
            pid!=owner || pid!=topPid || GetProp(hwnd,Marker(ticket))!=new IntPtr(1) || !GetClientRect(hwnd,out r) ||
            !AreDpiAwarenessContextsEqual(GetWindowDpiAwarenessContext(hwnd),GetWindowDpiAwarenessContext(page))) throw new InvalidDataException();
        if(r.Right<1 || r.Bottom<1 || r.Right>32768 || r.Bottom>32768) throw new InvalidDataException();
        return new Size(r.Right,r.Bottom);
    }
}
