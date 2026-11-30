using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Threading;
using System.Windows.Forms;

[assembly: AssemblyTitle("Homelab")]
[assembly: AssemblyProduct("Homelab")]
[assembly: AssemblyDescription("Homelab dashboard for Windows")]

internal static class DesktopProgram
{
    [STAThread]
    private static int Main(string[] args)
    {
        bool check = args.Length == 1 && args[0] == "--check-package";
        bool startup = args.Length == 1 && args[0] == "--startup";
        bool disconnected = args.Length == 1 && args[0] == "--updated-disconnected";
        bool leaseOnly = args.Length == 1 && args[0] == "--installation-lease";
        Guid challenge=Guid.Empty;
        long host=0;
        bool verify=args.Length==3 && args[0]=="--browser-verification" && Guid.TryParseExact(args[1],"D",out challenge) &&
            long.TryParse(args[2],System.Globalization.NumberStyles.None,System.Globalization.CultureInfo.InvariantCulture,out host) && host>0 && Console.IsInputRedirected;
        if ((!check && !leaseOnly && !startup && !disconnected && !verify && args.Length != 0) || !Environment.Is64BitProcess || Environment.OSVersion.Version.Major < 10) return 1;
        try
        {
            if (check) { DesktopSettings.PackageDirectory(Application.ExecutablePath); return 0; }
            if (leaseOnly) return InstallationProtocol.Run(InstallationLease.DirectoryPath);
            FileStream lease = InstallationLease.Open(InstallationLease.DirectoryPath, false);
            string installedVersion = null;
            bool reconnect = false;
            try
            {
                using (var identity = WindowsIdentity.GetCurrent())
                {
                    string directory = DesktopSettings.PackageDirectory(Application.ExecutablePath);
                    if (!Environment.UserInteractive || new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator))
                        throw new InvalidOperationException("Start Homelab in your normal Windows session without administrator privileges.");
                    if(verify) {
                        Application.EnableVisualStyles();
                        Application.SetCompatibleTextRenderingDefault(false);
                        using(var form=new VerificationWindow(challenge,new IntPtr(host))) Application.Run(form);
                        return 0;
                    }
                    bool created;
                    using (var instance = new Mutex(true, @"Global\Homelab.Mira.Computer.Desktop." + identity.User.Value, out created))
                    {
                        if (!created) { if (!startup) MiraNotice.ShowNotice(null, "Homelab is already running for this Windows account.", "Homelab"); return 1; }
                        Application.EnableVisualStyles();
                        Application.SetCompatibleTextRenderingDefault(false);
                        string settings = InstallationLease.DirectoryPath;
                        using (var form = new DesktopForm(directory, settings, delegate(bool release) {
                            if (release) { if (lease != null) lease.Dispose(); lease = null; }
                            else if (lease == null) lease = InstallationLease.Open(settings, false);
                        }, startup, !disconnected)) {
                            Application.Run(form);
                            installedVersion = form.InstalledVersion;
                            reconnect = form.ReconnectAfterUpdate;
                        }
                    }
                }
            } finally { if (lease != null) lease.Dispose(); }
            if (installedVersion != null) {
                // Setup installs side by side. Start only its verified version in the fixed per-user Programs tree,
                // after releasing the old single-instance mutex and disposing this process's WebView.
                string directory = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "Programs", "Homelab", "MiraComputer", "versions", installedVersion);
                string executable = Path.Combine(directory, "mira-computer-desktop.exe");
                try {
                    DesktopSettings.PackageDirectory(executable);
                    using (Process.Start(new ProcessStartInfo(executable, reconnect ? "" : "--updated-disconnected") {
                        WorkingDirectory = directory, UseShellExecute = false
                    })) { }
                } catch {
                    MiraNotice.ShowNotice(null, "Homelab was updated. Open Homelab from Start to use the new version.", "Update installed");
                }
            }
            return 0;
        }
        catch
        {
            if (!check && !leaseOnly && !startup && !verify) MiraNotice.ShowNotice(null, "Homelab could not start. Wait for any installation to finish, then use the complete local package in your normal Windows session without administrator privileges.", "Homelab");
            return 1;
        }
    }

    // Ordinary dashboard profile and identity flow, isolated from the agent's browser process and tabs.
    private sealed class VerificationWindow : Form
    {
        private readonly DesktopWebView web;
        private readonly IntPtr host;
        private readonly Guid challenge;
        private readonly int owner;
        private readonly System.Windows.Forms.Timer layout=new System.Windows.Forms.Timer {Interval=150};
        [DllImport("user32.dll")] private static extern IntPtr GetParent(IntPtr hwnd);
        internal VerificationWindow(Guid id,IntPtr parent)
        {
            owner=BrowserSurfacePipe.VerificationParent();
            host=parent; challenge=id;
            var size=BrowserSurfacePipe.CheckPanel(host,host,id,owner);
            TopLevel=false; ShowInTaskbar=false; FormBorderStyle=FormBorderStyle.None;
            Bounds=new Rectangle(Point.Empty,size);
            web=new DesktopWebView(InstallationLease.DirectoryPath,null,delegate { },id);
            web.VerificationFinished+=Close;
            web.VerificationBounds+=ClipDialog;
            Controls.Add(web);
            layout.Tick+=delegate {Fit();};
            Load+=async delegate {
                if(!Fit())return;
                layout.Start();
                ReadLifetime();
                await web.Open();
            };
        }
        // A child HWND cannot activate a new top-level window or cover another application.
        protected override CreateParams CreateParams
        {
            get {
                var value=base.CreateParams;
                value.Parent=host;
                value.Style=(value.Style & ~unchecked((int)0x80000000)) | 0x40000000;
                return value;
            }
        }
        private bool Fit()
        {
            try {
                if(GetParent(Handle)!=host)throw new InvalidDataException();
                var size=BrowserSurfacePipe.CheckPanel(host,Handle,challenge,owner);
                if(ClientSize!=size)Bounds=new Rectangle(Point.Empty,size);
                return true;
            } catch {Close();return false;}
        }
        private async void ReadLifetime()
        {
            try {
                using(var stdin=new StreamReader(Console.OpenStandardInput())) {
                    while(await System.Threading.Tasks.Task.Run(()=>stdin.ReadLine())=="cancel") {
                        if(IsDisposed)return;
                        web.CancelVerification();
                    }
                }
            } catch(IOException) {}
            if(!IsDisposed)Close();
        }
        private void ClipDialog(Rectangle bounds)
        {
            var visible=Rectangle.Intersect(ClientRectangle,bounds);
            if(visible.Width<1 || visible.Height<1)return;
            var previous=Region;
            Region=new Region(visible);
            if(previous!=null)previous.Dispose();
        }
        protected override void Dispose(bool disposing)
        {
            if(disposing)layout.Dispose();
            base.Dispose(disposing);
        }
    }
}
