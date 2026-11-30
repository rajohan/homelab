using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Win32;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;
using Homelab.Mira.Computer;
using Data = System.Collections.Generic.Dictionary<string, object>;

internal sealed class BrowserWindow : MiraWindow
{
    private sealed class Tab
    {
        internal readonly string Id = Guid.NewGuid().ToString();
        internal string Document = Guid.NewGuid().ToString();
        internal WebView2 View;
        internal BrowserViewport.Page Layout;
        internal bool Ready;
        internal CoreWebView2 Core { get { return View.CoreWebView2; } }
        internal ulong Navigation;
        internal TaskCompletionSource<bool> Loading;
        internal void ExpectDocument() { if (Loading==null) Loading=new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously); }
        internal void Loaded(ulong id) {
            if (Navigation!=id || Loading==null) return;
            var ready=Loading; Loading=null; ready.TrySetResult(true);
        }
        internal void Navigate(string url) { ExpectDocument(); Core.Navigate(url); }
    }
    private readonly List<Tab> tabs = new List<Tab>();
    private readonly string temporary = Guid.NewGuid().ToString();
    private CoreWebView2Environment environment;
    private string temporaryProfile, observed, observedDocument, observedTab;
    private DateTime observationUntil;
    private bool human, writable;
    private string previewId, previewTab, previewDocument, previewDigest;
    private Tab selected;
    private BrowserInput input;
    private FileStream profileLease;
    private bool foreground, ending, taskbarListed;
    private BrowserViewport viewport=BrowserViewport.Automatic;
    // The same WebView can remain mounted while a remote operator sizes its stream.
    // Mount, activation and explicit resize transfer ownership; passive layout never does.
    private bool nativePanelOwner;
    private int viewportGeneration;
    private readonly BrowserDevTools developerTools = new BrowserDevTools();
    private readonly BrowserSecurityPrompt securityPrompt = new BrowserSecurityPrompt();
    private readonly BrowserFiles files = new BrowserFiles();
    private string fileNotice, noticeObservation, noticeEpoch;
    private Task inspectorChange = Task.FromResult(true);
    private bool inputPreviewPending;
    private Task<Reading> previewReading;
    private readonly Panel pages = new Panel { Dock=DockStyle.Fill, BackColor=MiraWindow.Canvas };
    // A small local window can show the same full-resolution streamed page.
    // Its next local interaction returns the actual WebView to the native surface.
    private readonly PictureBox localPreview = new PictureBox { Visible=false,Dock=DockStyle.Fill,
        SizeMode=PictureBoxSizeMode.Zoom,BackColor=MiraWindow.Canvas,TabStop=false };
    private readonly Timer localPreviewTimer = new Timer { Interval=500 };
    private bool readingLocalPreview;
    private readonly Stopwatch localPreviewAge=new Stopwatch();
    private readonly BrowserChrome chrome = new BrowserChrome();
    private readonly BrowserContextMenu contextMenu=new BrowserContextMenu();
    private readonly BrowserSurface surface;

    private bool LocalPage { get { return foreground || surface.Active; } }
    private string PresentationEpoch { get { return foreground?localEpoch:surface.Epoch; } }
    private Rectangle localBounds;
    private FormWindowState localState;
    private bool changingTabs,changingViewport,deviceToolbar;
    private string chromeWarning;
    private int focusAddress;
    internal Func<string,Data,Task<string>> QueueLocalNavigation { private get; set; }
    private string localEpoch;
    private int localPresentation;
    private bool localNavigationPending, choosingDownload;
    private readonly Stopwatch remoteFileInput=new Stopwatch();
    private string chatPickerDocument;
    private bool RemoteFileInput { get { return remoteFileInput.IsRunning && remoteFileInput.ElapsedMilliseconds<2200; } }
    private Process verification;
    private Guid verificationId;

    internal BrowserWindow()
    {
        Text = "Homelab browser";
        ShowInTaskbar = true;
        StartPosition = FormStartPosition.Manual;
        ClientSize = new Size(1280, 800);
        MinimumSize = new Size(340,220);
        Icon=Icon.ExtractAssociatedIcon(Application.ExecutablePath);
        ShowWindowFrame(false);
        Content.Controls.Add(pages); Content.Controls.Add(chrome);
        pages.Controls.Add(localPreview);
        localPreview.MouseDown+=delegate { ClaimFocusedPanel(); };
        localPreview.VisibleChanged+=delegate {
            if(localPreview.Visible) localPreviewTimer.Start();
            else { localPreviewTimer.Stop(); SetLocalPreview(null); }
        };
        localPreviewTimer.Tick+=RefreshLocalPreview;
        pages.MouseDown+=delegate {
            if(verification==null || verification.HasExited)return;
            try { verification.StandardInput.WriteLine("cancel"); verification.StandardInput.Flush(); }
            catch(IOException) { }
        };

        surface=new BrowserSurface(pages,EndSession,delegate(double zoom) {
            if(selected!=null && selected.View.ZoomFactor!=zoom) { selected.View.ZoomFactor=zoom; ResizePage(); }
        },SurfaceMounted,delegate { contextMenu.Close(); localPreview.Visible=false; },delegate { ClaimNativePanel(false); },
            ()=>human && writable && !ending && !choosingDownload && verificationId==Guid.Empty && !securityPrompt.Pending);
        pages.ClientSizeChanged+=delegate { ResizePage(); };
        Activated+=delegate { if(foreground) ClaimFocusedPanel(); };
        ResizeEnd+=delegate { if(foreground) ClaimFocusedPanel(); RefreshChrome(); };
        chrome.Command += LocalCommand;
        chrome.KeyDown += LocalKey;
        // The dashboard displays only the WebView surface. Windows owns security prompts.
        Location = Screen.PrimaryScreen.WorkingArea.Location;
        Opacity = 0;
        SystemEvents.SessionSwitch += OnSessionSwitch;
    }
    protected override CreateParams CreateParams
    {
        get {
            var parameters=base.CreateParams;
            parameters.ExStyle=BrowserTaskbar.Style(parameters.ExStyle,taskbarListed);
            return parameters;
        }
    }
    protected override bool ShowWithoutActivation { get { return !foreground; } }
    private void OnSessionSwitch(object sender, SessionSwitchEventArgs args)
    {
        if (args.Reason == SessionSwitchReason.SessionLock || args.Reason == SessionSwitchReason.ConsoleDisconnect ||
            args.Reason == SessionSwitchReason.RemoteDisconnect || args.Reason == SessionSwitchReason.SessionLogoff)
            if (IsHandleCreated && !IsDisposed) BeginInvoke((Action)EndSession);
    }
    internal void EndSession()
    {
        if (ending) return;
        ending=true;
        contextMenu.Close();
        surface.Close();
        if (input!=null) input.InvalidatePointer();
        Close();
    }
    private async Task SurfaceMounted()
    {
        contextMenu.Close();
        // The page is already a child of the verified dashboard. Retire its
        // now-empty top-level presentation while keeping its HWND and tabs alive.
        ReturnToPanel();
        ClaimNativePanel(true);
        await LayoutPage(selected);
        await ArmLocalFiles();
    }

    private void ReturnToPanel()
    {
        if (!foreground) return;
        contextMenu.Close();
        localPreview.Visible=false;
        foreground = false;
        CloseDownloads();
        CloseVerification();
        localPresentation++;
        localEpoch=null;
        chromeWarning=null;
        localState=WindowState==FormWindowState.Maximized ? WindowState : FormWindowState.Normal;
        localBounds=WindowState==FormWindowState.Normal ? Bounds : RestoreBounds;
        Opacity = 0;
        BrowserTaskbar.Register(Handle,false);
        taskbarListed=false;
        WindowState=FormWindowState.Normal;
        chrome.Visible=false;
        ShowWindowFrame(false);
        ClientSize = new Size(1280,800);
        ResizePage();
        // Opacity keeps the page rendering for chat, but does not release its Win32 keyboard focus.
        if (ContainsFocus) BrowserTaskbar.ClearKeyboardFocus();
    }
    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        if (!ending && e.CloseReason == CloseReason.UserClosing) {
            e.Cancel = true;
            ReturnToPanel();
        }
        base.OnFormClosing(e);
    }
    private void RefreshChrome()
    {
        if (!foreground || selected==null || ending) return;
        var url = selected.Core.Source;
        Text = BrowserRuntime.Website(url) ? "Homelab browser  ·  " + new Uri(url).GetLeftPart(UriPartial.Authority) : "Homelab browser";
        chrome.Render(new {tabs=Workspace(),documentId=selected.Document,deviceToolbar,busy=changingTabs || changingViewport || localNavigationPending || files.Busy,downloads=files.Downloads,warning=chromeWarning,focusAddress});
    }
    protected override void OnDpiChanged(DpiChangedEventArgs e)
    {
        base.OnDpiChanged(e);
        if (chrome!=null) chrome.Measure();
    }

    private void AddressFocus()
    {
        if(surface.Active) { surface.Request(BrowserSurfacePipe.FocusAddress); return; }
        chrome.Focus();
        focusAddress++;
        RefreshChrome();
    }
    private async void LocalCommand(Data command)
    {
        if (!LocalPage || !human || !writable || ending || files.Busy || changingTabs || localNavigationPending) return;
        try {
            chromeWarning=null;
            string operation=BrowserProtocol.Str(command,"action",16);
            if(operation=="saveToChat" && foreground && files.Downloads && PresentationEpoch!=null &&
                selected.Id==BrowserProtocol.Str(command,"tabId",36)) {
                var tab=selected; string doc=tab.Document, grant=PresentationEpoch;
                await ArmLocalFiles();
                if(!human || !foreground || tab!=selected || doc!=tab.Document || PresentationEpoch!=grant) return;
                await files.SetChatPicker(tab.Core,doc,grant,true);
                chatPickerDocument=doc;
                chromeWarning="Choose a download link on the page within 30 seconds. Confirm it in the chat.";
                return;
            }
            if(operation=="deviceToolbar" || operation=="setViewport" || operation=="matchViewport") {
                if(!foreground || localEpoch==null || selected.Id!=BrowserProtocol.Str(command,"tabId",36)) return;
                if(operation=="deviceToolbar") deviceToolbar=!deviceToolbar;
                else await SetViewport(command,true,operation=="matchViewport");
                return;
            }
            if(operation=="downloads") {
                if(selected.Id==BrowserProtocol.Str(command,"tabId",36)) ShowDownloads(selected);
                return;
            }
            if (operation=="devtools") {
                if (selected.Id!=BrowserProtocol.Str(command,"tabId",36)) return;
                await ToggleInspector(selected);
                return;
            }
            string epoch=PresentationEpoch;
            int presentation=localPresentation;
            if (epoch==null) { chromeWarning="Browser control changed. Take control again in the dashboard."; return; }
            var request=CheckedNavigation(operation,command);
            localNavigationPending=true;
            RefreshChrome();
            var status=QueueLocalNavigation==null ? "unavailable" : await QueueLocalNavigation(epoch,request);
            if (!LocalPage || !human || ending || PresentationEpoch!=epoch || localPresentation!=presentation) return;
            Guid challenge;
            if (Guid.TryParseExact(status,"D",out challenge)) {
                // The embedded dashboard already renders this challenge. Detached mode uses
                // the separate, trusted app profile. The website never handles verification.
                if(foreground) OpenVerification(challenge);
            }
            else if (status!="accepted") chromeWarning="Could not confirm navigation. Check the tabs in the dashboard.";
        } catch (InvalidOperationException) {
            chromeWarning="The tab changed. Select it again to continue.";
        } catch (InvalidDataException) {
            chromeWarning="Enter an allowed HTTP or HTTPS address.";
        } catch (System.Runtime.InteropServices.COMException) {
            chromeWarning="The browser could not complete this action.";
        } finally { localNavigationPending=false; RefreshChrome(); }
    }
    private void OpenVerification(Guid challenge)
    {
        if(verification!=null && !verification.HasExited && verificationId==challenge) return;
        CloseVerification();
        string executable=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"mira-computer-desktop.exe");
        try {
            verificationId=challenge;
            BrowserSurfacePipe.Mark(pages.Handle,challenge);
            var page=pages.Handle.ToInt64().ToString(System.Globalization.CultureInfo.InvariantCulture);
            verification=Process.Start(new ProcessStartInfo(executable,"--browser-verification "+challenge.ToString("D")+" "+page) {
                UseShellExecute=false,RedirectStandardInput=true,WorkingDirectory=AppDomain.CurrentDomain.BaseDirectory
            });
            if(verification==null)throw new System.ComponentModel.Win32Exception();
            var child=verification;
            child.EnableRaisingEvents=true;
            child.Exited+=delegate {
                if(IsHandleCreated && !IsDisposed)
                    BeginInvoke((Action)delegate { if(verification==child)CloseVerification(); });
            };
            chrome.Enabled=false;
            if(selected!=null)selected.View.Enabled=false;
        } catch(System.ComponentModel.Win32Exception) {
            CloseVerification();
            chromeWarning="Open the verification dialog in the chat to continue.";
        }
    }
    private void CloseVerification()
    {
        if(verificationId==Guid.Empty && verification==null)return;
        if(verificationId!=Guid.Empty && pages.IsHandleCreated)BrowserSurfacePipe.Unmark(pages.Handle,verificationId);
        verificationId=Guid.Empty;
        if(verification!=null) {
            try { verification.StandardInput.Close(); }
            catch(IOException) { }
            finally { verification.Dispose();verification=null; }
        }
        chrome.Enabled=true;
        if(selected!=null && !selected.View.IsDisposed)selected.View.Enabled=true;
    }
    private Data CheckedNavigation(string action,Data command)
    {
        var result=new Data {{"action",action}};
        if (action=="open") {
            if (tabs.Count>=8) throw new InvalidOperationException();
            if(command.ContainsKey("url")) {
                var link=BrowserProtocol.Str(command,"url",2048);
                if(!BrowserRuntime.Website(link)) throw new InvalidDataException();
                result.Add("url",link);
            }
            return result;
        }
        var id=BrowserProtocol.Str(command,"tabId",36);
        if (!tabs.Any(t=>t.Ready && t.Id==id)) throw new InvalidOperationException();
        result.Add("tabId",id);
        if (action=="select" || action=="close") return result;
        if (selected.Id!=id) throw new InvalidOperationException();
        if (action=="navigate") {
            var url=BrowserProtocol.Str(command,"url",2048);
            if (!BrowserRuntime.Website(url)) throw new InvalidDataException();
            result.Add("url",url);
        } else if (action!="back" && action!="forward" && action!="reload") throw new InvalidDataException();
        return result;
    }
    private bool Shortcut(Keys key)
    {
        if (!LocalPage || !human || !writable || ending || selected==null || verification!=null) return false;
        if (key==(Keys.Control|Keys.L) || key==(Keys.Alt|Keys.D)) {
            BeginInvoke((Action)delegate { if (LocalPage && human && !ending) AddressFocus(); }); return true;
        }
        string action;
        var tab=selected;
        var modifiers=key&Keys.Modifiers;
        var code=key&Keys.KeyCode;
        if ((modifiers==Keys.Control || modifiers==(Keys.Control|Keys.Shift)) &&
            (code==Keys.Oemplus || code==Keys.Add || code==Keys.OemMinus || code==Keys.Subtract || code==Keys.D0 || code==Keys.NumPad0)) {
            double step=code==Keys.Oemplus || code==Keys.Add ? 1.2 : 1/1.2;
            var zoom=code==Keys.D0 || code==Keys.NumPad0 ? 1 : Math.Min(3,Math.Max(0.5,tab.View.ZoomFactor*step));
            BeginInvoke((Action)delegate { if (LocalPage && human && !ending && tab==selected) { tab.View.ZoomFactor=zoom; ResizePage(); InvalidateDocument(); } });
            return true;
        }
        if (key==(Keys.Control|Keys.Shift|Keys.M) && foreground) action="deviceToolbar";
        else if (key==(Keys.Control|Keys.J)) action="downloads";
        else if (key==Keys.F12) action="devtools";
        else if (key==(Keys.Control|Keys.T)) action="open";
        else if (key==(Keys.Control|Keys.W)) action="close";
        else if (key==(Keys.Alt|Keys.Left)) action="back";
        else if (key==(Keys.Alt|Keys.Right)) action="forward";
        else if (key==Keys.F5 || key==(Keys.Control|Keys.R)) action="reload";
        else {
            var ready=tabs.Where(t=>t.Ready).ToList();
            int index=ready.IndexOf(selected);
            if (key==(Keys.Control|Keys.Tab)) index=(index+1)%ready.Count;
            else if (key==(Keys.Control|Keys.Shift|Keys.Tab)) index=(index+ready.Count-1)%ready.Count;
            else if ((key&Keys.Modifiers)==Keys.Control && (key&Keys.KeyCode)>=Keys.D1 && (key&Keys.KeyCode)<=Keys.D9) {
                index=(key&Keys.KeyCode)==Keys.D9 ? ready.Count-1 : (int)(key&Keys.KeyCode)-(int)Keys.D1;
                if (index>=ready.Count) return true;
            } else return false;
            tab=ready[index]; action="select";
        }
        if ((action=="back"&&!tab.Core.CanGoBack) || (action=="forward"&&!tab.Core.CanGoForward) ||
            (action=="open"&&tabs.Count>=8)) return true;
        if (action=="close" && tabs.Count==1) { ReturnToPanel(); return true; }
        var command=new Data {{"action",action},{"tabId",tab.Id}};
        BeginInvoke((Action)delegate { LocalCommand(command); });
        return true;
    }
    private void LocalKey(object sender,KeyEventArgs e)
    {
        if ((sender==chrome || selected!=null && sender==selected.View) && Shortcut(e.KeyData)) {
            e.Handled=true; e.SuppressKeyPress=true;
        }
    }
    protected override bool ProcessCmdKey(ref Message message, Keys key)
    {
        return Shortcut(key) || base.ProcessCmdKey(ref message,key);
    }

    internal async Task<object> Dispatch(string method, Data data)
    {
        if(method=="verificationChanged") {
            var prompt=data["challenge"] as Data;
            if(prompt==null) CloseVerification();
            else if(foreground && human && !ending && PresentationEpoch==BrowserProtocol.Str(prompt,"epoch",36))
                OpenVerification(Guid.ParseExact(BrowserProtocol.Str(prompt,"id",36),"D"));
            return new {ok=true};
        }
        if (method == "initialize") {
            if (environment != null) throw new InvalidDataException();
            var origins = data["origins"] as object[];
            if (origins == null || origins.Length != 1 || !Object.Equals(origins[0], "connected-web"))
                throw new InvalidDataException();
            var mode = BrowserProtocol.Str(data, "mode", 12);
            if (mode != "view" && mode != "control") throw new InvalidDataException();
            writable = mode == "control";
            files.Uploads=writable && data.ContainsKey("uploads") && BrowserProtocol.Bool(data,"uploads");
            files.Downloads=writable && data.ContainsKey("downloads") && BrowserProtocol.Bool(data,"downloads");
            string url = BrowserProtocol.Str(data, "initialUrl", 2048);
            if (url != "about:blank" && !BrowserRuntime.Website(url)) throw new InvalidDataException();
            string root = BrowserRuntime.ProfileRoot;
            string profile = temporaryProfile = Path.Combine(root, "temporary", temporary);
            if (data.ContainsKey("savedProfileId")) {
                string owner = Guid.ParseExact(BrowserProtocol.Str(data, "ownerId", 36), "D").ToString();
                string id = Guid.ParseExact(BrowserProtocol.Str(data, "savedProfileId", 36), "D").ToString();
                var ownerDirectory = Path.Combine(root,"saved",owner);
                profileLease = BrowserRuntime.LockProfile(ownerDirectory,id);
                profile = Path.Combine(ownerDirectory,id);
                temporaryProfile = null;
            }
            BrowserRuntime.CheckDirectory(profile);
            await BrowserFiles.RecoverStaging();
            environment = await BrowserRuntime.Open(profile);
            if (data.ContainsKey("restoredTabs")) {
                var saved = BrowserProtocol.Map(data["restoredTabs"]);
                var urls = saved["urls"] as object[];
                if (urls == null || urls.Length < 1 || urls.Length > 8) throw new InvalidDataException();
                int active = BrowserProtocol.Int(saved, "selected", 0, urls.Length - 1);
                foreach (var item in urls) {
                    var website = item as string;
                    if (item != null && (website == null || !BrowserRuntime.Website(website))) throw new InvalidDataException();
                    await Add(website ?? "about:blank");
                }
                SelectTab(tabs[active]);
            } else await Add(url);
            return new { version = 1, driver = "chromium-live-3" };
        }
        if (selected == null || IsDisposed) throw new InvalidOperationException();
        if(method=="operatorEmbed") {
            if(!human || !writable || ending) throw new InvalidOperationException();
            string grant=Guid.ParseExact(BrowserProtocol.Str(data,"epoch",36),"D").ToString();
            string prior=data.ContainsKey("ticket")?Guid.ParseExact(BrowserProtocol.Str(data,"ticket",36),"D").ToString():null;
            if(prior==null && (selected.Id!=BrowserProtocol.Str(data,"tabId",36) || selected.Document!=BrowserProtocol.Str(data,"documentId",36)))
                throw new InvalidOperationException();
            bool takeover=data.ContainsKey("takeover") && BrowserProtocol.Bool(data,"takeover");
            if(takeover && prior!=null) throw new InvalidDataException();
            if(prior==null && !foreground) await ArmFiles(data);
            return surface.Offer(grant,prior,foreground,takeover,selected.Id,selected.Document);
        }
        if (!files.AllowsWhileBusy(method,data)) throw new InvalidOperationException("File transfer is in progress.");
        if (method == "control") {
            bool next = BrowserProtocol.Bool(data, "human");
            if (next && !writable) throw new InvalidOperationException();
            if (next != human) {
                human = next;
                if(!next) {
                    surface.Close();
                    CloseDownloads();
                    if(ContainsFocus) BrowserTaskbar.ClearKeyboardFocus();
                }
                try { await input.CancelPointer(); }
                catch { EndSession(); throw; }
                InvalidateObservation();
                if (!next) {
                    ReturnToPanel();
                    files.Clear();
                    await files.Disarm();
                    try { await inspectorChange; await developerTools.Close(); }
                    catch { EndSession(); throw; }
                }
            }
            return new { ok = true };
        }
        if (method == "preview") return await Preview(data);
        if (method == "fileGesture") return await FileGesture(data);
        if (method.StartsWith("upload",StringComparison.Ordinal) || method.StartsWith("download",StringComparison.Ordinal)) {
            bool chatTransfer=method=="downloadBegin" ? data.ContainsKey("chatOrigin") :
                (method=="downloadPart"||method=="downloadFinish") && files.ChatDownloadPending;
            if (!writable || chatTransfer==human) throw new InvalidOperationException();
            try { return await files.Transfer(method,data,ConsumeFile); }
            finally { if (!method.EndsWith("Part",StringComparison.Ordinal) || !files.Busy) RefreshChrome(); }
        }
        if (method == "operatorDevTools") {
            if (!human || !writable || selected.Id != BrowserProtocol.Str(data,"tabId",36) ||
                selected.Document != BrowserProtocol.Str(data,"documentId",36)) throw new InvalidOperationException();
            await ToggleInspector(selected);
            return new { ok = true };
        }
        if (method == "operatorForeground") {
            if (!human || !writable || selected.Id != BrowserProtocol.Str(data,"tabId",36) ||
                selected.Document != BrowserProtocol.Str(data,"documentId",36)) throw new InvalidOperationException();
            var epoch=Guid.ParseExact(BrowserProtocol.Str(data,"epoch",36),"D").ToString();
            NativeWindows.ReadyDesktop();
            var requested=selected;

            surface.Close();
            var document=selected.Document;
            await ArmFiles(data);
            if (!foreground) {
                chrome.Visible=true;
                try {
                    await chrome.Open(environment);
                    if (ending || !human || selected!=requested || requested.Document!=document)
                        throw new InvalidOperationException();
                } catch { if (!ending) chrome.Visible=false; throw; }
                foreground = true;
                ShowWindowFrame(true);
                var area=Screen.FromRectangle(localBounds.IsEmpty?Bounds:localBounds).WorkingArea;
                var size=localBounds.IsEmpty ? new Size(1280,800) : localBounds.Size;
                var width=Math.Min(size.Width,area.Width); var height=Math.Min(size.Height,area.Height);
                Bounds=new Rectangle(localBounds.IsEmpty ? area.Left+(area.Width-width)/2 : Math.Max(area.Left,Math.Min(area.Right-width,localBounds.Left)),
                    localBounds.IsEmpty ? area.Top+(area.Height-height)/2 : Math.Max(area.Top,Math.Min(area.Bottom-height,localBounds.Top)),width,height);
                WindowState=localState;
            }
            localEpoch=epoch;
            ClaimNativePanel(true);
            await ArmLocalFiles();
            localPresentation++;
            chromeWarning=null;
            RefreshChrome();
            Opacity = 1;
            if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Normal;
            await LayoutPage(selected);
            bool listed=taskbarListed=BrowserTaskbar.Register(Handle,true);
            if (Enabled) {
                BrowserTaskbar.SetForegroundWindow(Handle);
                if(BrowserTaskbar.GetForegroundWindow()==Handle) selected.View.Focus();
            }
            bool focused=BrowserTaskbar.GetForegroundWindow()==Handle;
            if (!focused) {
                if (!listed) throw new InvalidOperationException("Windows could not surface the browser.");
                BrowserTaskbar.Flash(Handle);
            }
            return new {ok=true,focused};
        }
        if (method == "operatorClipboard") {
            if (!human || !writable || selected.Id != BrowserProtocol.Str(data,"tabId",36) ||
                selected.Document != BrowserProtocol.Str(data,"documentId",36)) throw new InvalidOperationException();
            return await input.Clipboard(BrowserProtocol.Map(data["command"]));
        }
        if(method=="operatorViewport") {
            string presentation=data.ContainsKey("presentation")?BrowserProtocol.Str(data,"presentation",6):"stream";
            if(presentation!="stream" && presentation!="native") throw new InvalidDataException();
            return await SetViewport(data,presentation=="native");
        }
        if (method=="act" || method=="operatorInput" || method=="operatorContext") await LayoutPage(selected);
        if (method == "operatorContext") {
            var tab=selected; var current=input;
            string doc=BrowserProtocol.Str(data,"documentId",36);
            Func<bool> allowed=()=>human && writable && !ending && selected==tab && input==current && tab.Document==doc;
            if (!allowed() || tab.Id!=BrowserProtocol.Str(data,"tabId",36)) throw new InvalidOperationException();
            string link=await current.ContextLink(data);
            if(!allowed()) throw new InvalidOperationException();
            return new {link};
        }
        if (method == "operatorInput") {
            var tab=selected;
            var current=input;
            var document=BrowserProtocol.Str(data,"documentId",36);
            Func<bool> authorized=()=>human && writable && !ending && input==current && tab.Document==document;
            if (!authorized() || tab.Id!=BrowserProtocol.Str(data,"tabId",36)) throw new InvalidOperationException();
            Data feedback=null;
            if (data.ContainsKey("preview")) {
                feedback=BrowserProtocol.Map(data["preview"]);
                object prior;
                Guid valid;
                if (feedback.Count!=1 || !feedback.TryGetValue("previousFrame",out prior) ||
                    prior!=null && !Guid.TryParseExact(prior as string,"D",out valid)) throw new InvalidDataException();
            }
            var command=BrowserProtocol.Map(data["input"]);
            var action=BrowserProtocol.Str(command,"action",16);
            if (action=="move") {
                var cursor=await current.Hover(command);
                if (!authorized()) throw new InvalidOperationException();
                return new {effect="unverified",cursor};
            }
            var grant=data.ContainsKey("epoch")?BrowserProtocol.Str(data,"epoch",36):null;
            if (action!="pointer_move" && action!="pointer_cancel") {
                remoteFileInput.Restart();
                files.RemoteDownloads=true;
                await ArmFiles(data);
                if(grant!=null && chatPickerDocument==document) {
                    chatPickerDocument=null;
                    await files.SetChatPicker(tab.Core,document,grant,false);
                }
            }
            if (!authorized()) throw new InvalidOperationException();
            string recipient=data.ContainsKey("recipient")?Guid.ParseExact(BrowserProtocol.Str(data,"recipient",36),"D").ToString():null;
            bool marked=false;
            // Multiple dashboards may share a grant. Bind routing to this individual
            // dispatched click in the isolated world, never to the last polled viewer.
            if(recipient!=null && grant!=null && files.Downloads &&
                (!LocalPage || BrowserTaskbar.GetForegroundWindow()!=BrowserSurfacePipe.Root(pages.Handle))) {
                current.BeforeFileClick=async delegate(double? x,double? y) {
                    if(!authorized()) throw new InvalidOperationException();
                    marked=true;
                    await files.SetRecipient(tab.Core,document,grant,recipient,x,y);
                };
            }
            Exception inputFailure=null;
            try { await current.OperatorAct(command,authorized); }
            catch(Exception e) { inputFailure=e; }
            finally { current.BeforeFileClick=null; }
            if(marked && authorized()) await files.SetRecipient(tab.Core,document,grant,null,null,null);
            if(inputFailure!=null) throw new InvalidOperationException("Browser input did not complete.",inputFailure);
            if (feedback!=null && authorized() && !inputPreviewPending) {
                // Keep at most one optional capture in flight. A successful input always has
                // its ordinary receipt, including when navigation or a slow compositor wins.
                inputPreviewPending=true;
                var capture=TryInputPreview(feedback);
                if (await Task.WhenAny(capture,Task.Delay(350))==capture && authorized()) {
                    var frame=await capture;
                    if (frame!=null) return new {effect="unverified",preview=frame};
                }
            }
            return new { effect = "unverified" };
        }
        if (method == "workspace") {
            if (data.ContainsKey("input")) {
                if (!human || !writable) throw new InvalidOperationException();
                var command=BrowserProtocol.Map(data["input"]);
                await TabCommand(command);
                if (foreground && human && BrowserTaskbar.GetForegroundWindow()==Handle) {
                    if (Object.Equals(command["action"],"open") && !command.ContainsKey("url")) AddressFocus();
                    else selected.View.Focus();
                }
            }
            return Workspace();
        }
        if (method == "clipboard") {
            if (!human || !writable) throw new InvalidOperationException();
            return await input.Clipboard(data);
        }
        bool byOperator = data.ContainsKey("operator") && BrowserProtocol.Bool(data,"operator");
        if (method == "observe" || method == "tabs") {
            if (human != byOperator) throw new InvalidOperationException();
            if (method == "tabs") {
                Data change = BrowserProtocol.Map(data["input"]);
                if (!writable && BrowserProtocol.Str(change,"action",16) != "list") throw new InvalidOperationException();
                await TabCommand(change);
            }
            return await Observe();
        }
        if (human || !writable) throw new InvalidOperationException();
        if (method == "navigate") {
            string url = BrowserProtocol.Str(data,"url",2048);
            if (!BrowserRuntime.Website(url)) throw new InvalidDataException();
            selected.Navigate(url);
            InvalidateObservation();
            return new { url };
        }
        if (method != "act" || BrowserProtocol.Str(data,"observationId",36) != observed ||
            observedTab != selected.Id || observedDocument != selected.Document || DateTime.UtcNow >= observationUntil)
            throw new InvalidOperationException();
        observed = null;
        await input.Act(data);
        return new { effect = "unverified" };
    }

    private void CloseDownloads() {
        foreach(var tab in tabs) if(tab.Ready && tab.Core.IsDefaultDownloadDialogOpen) tab.Core.CloseDefaultDownloadDialog();
    }
    private async Task ArmLocalFiles()
    {
        if(!LocalPage || !human || !writable || selected==null || PresentationEpoch==null) return;
        files.RemoteDownloads=RemoteFileInput;
        await ArmFiles(new Data{{"epoch",PresentationEpoch}});
    }
    private void ShowDownloads(Tab tab)
    {
        if(!human || !writable || !LocalPage || !files.Downloads || selected!=tab || ending) return;
        if(tab.Core.IsDefaultDownloadDialogOpen) tab.Core.CloseDefaultDownloadDialog();
        else tab.Core.OpenDefaultDownloadDialog();
    }
    private sealed class DownloadOwner : IWin32Window
    {
        internal DownloadOwner(IntPtr parent) { Handle=parent; }
        public IntPtr Handle { get; private set; }
    }
    private void ChooseDownload(Tab tab,CoreWebView2DownloadStartingEventArgs e)
    {
        // A CDP input can also set web user activation. Only Windows' owned Save
        // dialog can authorize a destination on the paired machine.
        e.Cancel=true; e.Handled=true;
        if(!LocalPage || !human || !writable || ending || tab!=selected || !files.Downloads ||
            RemoteFileInput || choosingDownload || !BrowserRuntime.Website(tab.Core.Source)) return;
        var parent=BrowserSurfacePipe.Root(pages.Handle);
        if(parent==IntPtr.Zero || parent!=BrowserTaskbar.GetForegroundWindow()) return;
        string doc=tab.Document, grant=PresentationEpoch, uri=e.DownloadOperation.Uri;
        if(!BrowserRuntime.Website(uri) && !(uri.StartsWith("blob:",StringComparison.Ordinal) && BrowserRuntime.Website(uri.Substring(5)))) return;
        Uri origin=new Uri(uri.StartsWith("blob:",StringComparison.Ordinal)?uri.Substring(5):uri);
        Func<bool> current=()=>human && writable && LocalPage && !ending && !RemoteFileInput && grant!=null &&
            PresentationEpoch==grant && selected==tab && tab.Document==doc && BrowserSurfacePipe.Root(pages.Handle)==parent;
        var deferred=e.GetDeferral();
        choosingDownload=true;
        BeginInvoke((Action)(async delegate {
            try {
                if(!current() || !await files.IsLocalActivation(tab.Core,doc,grant) ||
                    !current() || BrowserTaskbar.GetForegroundWindow()!=parent) return;
                using(var choose=new SaveFileDialog {Title="Save file from "+origin.GetLeftPart(UriPartial.Authority),
                    FileName=Path.GetFileName(e.ResultFilePath),AddExtension=false,CheckPathExists=true,
                    ValidateNames=true,OverwritePrompt=true,RestoreDirectory=true,Filter="All files (*.*)|*.*"}) {
                    if(choose.ShowDialog(new DownloadOwner(parent))!=DialogResult.OK || !current()) return;
                    e.ResultFilePath=choose.FileName;
                    e.Handled=false;
                    e.Cancel=false;
                }
            } catch(Exception) { /* Navigation or a stopped local presentation cancels the save. */ }
            finally {
                choosingDownload=false;
                try { deferred.Complete(); } catch(System.Runtime.InteropServices.COMException) { }
            }
        }));
    }

    private async Task ToggleInspector(Tab tab)
    {
        if (tab != selected || !human || !writable || !inspectorChange.IsCompleted) return;
        NativeWindows.ReadyDesktop();
        try { inspectorChange = developerTools.Toggle(tab.Core); await inspectorChange; }
        catch { EndSession(); throw; }
    }

    private void InvalidateObservation() { observed = null; files.Clear(); if (input != null) input.Reset(); }
    private void InvalidateDocument()
    {
        contextMenu.Close();
        SetLocalPreview(null);
        if (input!=null) input.InvalidatePointer();
        InvalidateObservation();
    }
    private void StartObservation()
    {
        observed=Guid.NewGuid().ToString();
        observedDocument=selected.Document; observedTab=selected.Id;
        observationUntil=DateTime.UtcNow.AddSeconds(human ? 60 : 10);
    }
    private BrowserFiles.Target ConsumeFile(Data action,bool upload)
    {
        var tab=selected;
        string doc=tab.Document;
        DateTime until=observationUntil;
        string approvedOrigin=action.ContainsKey("chatOrigin")?BrowserProtocol.Str(action,"chatOrigin",2048):null;
        bool chat=approvedOrigin!=null;
        if (human==chat || !writable || !BrowserRuntime.Website(tab.Core.Source) ||
            (chat&&(upload||new Uri(tab.Core.Source).Scheme!="https"||new Uri(tab.Core.Source).GetLeftPart(UriPartial.Authority)!=approvedOrigin)) ||
            BrowserProtocol.Str(action,"observationId",36)!=observed || observedDocument!=doc || observedTab!=tab.Id || DateTime.UtcNow>=until)
            throw new InvalidOperationException("File observation changed.");
        var target=input.File(BrowserProtocol.Str(action,"ref",32),upload);
        target.Core=tab.Core; target.Origin=new Uri(tab.Core.Source).GetLeftPart(UriPartial.Authority);
        target.ChatDocument=chat;
        target.Current=()=> !IsDisposed && human!=chat && selected==tab && tab.Document==doc && DateTime.UtcNow<until;
        observed=null;
        return target;
    }
    private async Task ArmFiles(Data data)
    {
        if (!human || !data.ContainsKey("epoch") || data["epoch"]==null || !BrowserRuntime.Website(selected.Core.Source)) return;
        var tab=selected; string doc=tab.Document;
        await files.Arm(tab.Core,doc,Guid.ParseExact(BrowserProtocol.Str(data,"epoch",36),"D").ToString());
        if (selected!=tab || tab.Document!=doc || !human) throw new InvalidOperationException();
    }
    private async Task<object> FileGesture(Data data)
    {
        string epoch=null;
        if (human && data["epoch"]!=null) epoch=Guid.ParseExact(BrowserProtocol.Str(data,"epoch",36),"D").ToString();
        var tab=selected;
        string doc=tab.Document, url=tab.Core.Source;
        string cleared=null;
        if (fileNotice!=null && (noticeEpoch!=epoch || observed!=noticeObservation || DateTime.UtcNow>=observationUntil)) {
            cleared=fileNotice; fileNotice=null;
            if (observed==noticeObservation) InvalidateObservation();
        }
        BrowserFiles.Target target=null;
        files.RemoteDownloads=!LocalPage || RemoteFileInput;
        bool reset=false;
        try { target=await files.Sample(BrowserRuntime.Website(url)?tab.Core:null,doc,epoch); }
        catch { reset=true; }
        if (reset) await files.Disarm();
        if (target==null || !human || tab!=selected || doc!=tab.Document || url!=tab.Core.Source)
            return cleared==null ? null : (object)new {cleared};
        StartObservation();
        var reference=input.AddGesture(target);
        fileNotice=Guid.NewGuid().ToString(); noticeObservation=observed; noticeEpoch=epoch;
        var request=new Data {
            {"id",fileNotice},{"kind",target.Upload?"upload":"download"},{"observationId",observed},{"ref",reference},
            {"origin",new Uri(url).GetLeftPart(UriPartial.Authority)},{"label",target.Label},{"suggestedName",target.Name},
            {"expiresAt",observationUntil.ToString("yyyy-MM-ddTHH:mm:ss.fffZ",System.Globalization.CultureInfo.InvariantCulture)}
        };
        if(!target.Upload && target.ToChat) {
            chatPickerDocument=null;
            request.Add("destination","chat");
            chromeWarning="Confirm the selected file in your Homelab chat.";
            RefreshChrome();
        } else if(!target.Upload && target.Recipient!=null) request.Add("recipient",target.Recipient);
        return new {observationId=observed,url,title="",refs=input.Refs.ToArray(),fileRequest=request};
    }
    // A late input or resize measured in the previous coordinate space must fail,
    // including handoffs whose dimensions happen to be identical.
    private void FenceViewport()
    {
        viewportGeneration++;
        foreach(var page in tabs) page.Document=Guid.NewGuid().ToString();
        InvalidateDocument(); input.Frame(0,0);
    }
    private void ClaimFocusedPanel()
    {
        if(LocalPage && BrowserTaskbar.GetForegroundWindow()==BrowserSurfacePipe.Root(pages.Handle)) ClaimNativePanel(false);
    }
    private void ClaimNativePanel(bool handoff)
    {
        if(!human || !writable || ending || selected==null || input==null || !LocalPage || PresentationEpoch==null ||
            files.Busy || choosingDownload || verificationId!=Guid.Empty || securityPrompt.Pending) return;
        if(nativePanelOwner && !handoff) return;
        nativePanelOwner=true;
        FenceViewport();
        ResizePage(); RefreshChrome();
    }
    private async Task<object> SetViewport(Data data,bool nativeControl,bool match=false)
    {
        var tab=selected;
        var document=BrowserProtocol.Str(data,"documentId",36);
        if(!human || !writable || tab.Id!=BrowserProtocol.Str(data,"tabId",36) || tab.Document!=document ||
            changingViewport || ending || choosingDownload || verificationId!=Guid.Empty || securityPrompt.Pending) throw new InvalidOperationException();
        if(nativeControl && !LocalPage) throw new InvalidOperationException();
        var choice=match ? NativePanelSize() : BrowserViewport.Read(BrowserProtocol.Map(data["viewport"]));
        if(choice.FollowsPanel && nativeControl) choice=NativePanelSize();
        if(!choice.Same(viewport) || nativePanelOwner!=nativeControl) {
            changingViewport=true;
            try {
                await input.CancelPointer();
                if(ending || !human || tab!=selected || tab.Document!=document || choosingDownload || verificationId!=Guid.Empty || securityPrompt.Pending) throw new InvalidOperationException();
                if(nativeControl && !LocalPage) throw new InvalidOperationException();
                var previous=viewport;
                bool previousOwner=nativePanelOwner;
                viewport=choice; nativePanelOwner=nativeControl;
                FenceViewport();
                int submitted=viewportGeneration;
                Exception failure=null;
                try { await Task.WhenAll(tabs.Where(t=>t.Ready).Select(LayoutPage)); }
                catch(Exception error) { failure=error; }
                if(failure!=null) {
                    if(submitted==viewportGeneration) {
                        viewport=previous; nativePanelOwner=previousOwner;
                        FenceViewport();
                        await Task.WhenAll(tabs.Where(t=>t.Ready).Select(LayoutPage));
                    }
                    throw new InvalidOperationException("The selected viewport is unavailable.",failure);
                }
                if(submitted!=viewportGeneration) throw new InvalidOperationException("Browser presentation changed.");
            } finally { changingViewport=false; RefreshChrome(); }
        }
        return new {ok=true,viewport=viewport.Value};
    }
    private BrowserViewport NativePanelSize()
    {
        return BrowserViewport.Match(pages.ClientSize,selected.View.DeviceDpi,selected.View.ZoomFactor);
    }
    private Task LayoutPage(Tab tab)
    {
        if(tab==null || tab.Layout==null) return Task.FromResult(true);
        bool native=tab==selected && LocalPage;
        if(native && nativePanelOwner && viewport.FollowsPanel) {
            var current=NativePanelSize();
            if(!current.Same(viewport)) viewport=current;
        }
        if(tab==selected) {
            bool mirror=native && !nativePanelOwner && viewport!=BrowserViewport.Automatic &&
                (viewport.Width>pages.ClientSize.Width || viewport.Height>pages.ClientSize.Height);
            localPreview.Visible=mirror;
            if(mirror && pages.Controls.GetChildIndex(localPreview)!=0) localPreview.BringToFront();
        }
        return tab.Layout.Layout(viewport,pages.ClientSize,native,nativePanelOwner);
    }
    private async void ResizePage()
    {
        if(ending || selected==null || viewport==BrowserViewport.Automatic) return;
        try { await LayoutPage(selected); }
        catch(Exception) { /* The next explicit read/input retries a renderer whose layout changed during navigation. */ }
    }
    private void SelectTab(Tab tab)
    {
        InvalidateDocument();
        if (selected != null) selected.View.Visible = false;
        selected = tab;
        selected.View.Visible = true;
        selected.View.BringToFront();
        // A closed tab destroys its renderer and its pressed state together.
        input = new BrowserInput(tab.Core,tab.Layout,delegate { if (tabs.Contains(tab)) EndSession(); });
        ResizePage();
        chromeWarning=null;
        RefreshChrome();
    }
    private async Task<Tab> Add(string url, Func<bool> allowed=null)
    {
        if (tabs.Count >= 8 || (url != "about:blank" && !BrowserRuntime.Website(url))) throw new InvalidOperationException();
        var tab = new Tab { View = new WebView2 { Dock = DockStyle.Fill, AllowExternalDrop = false, DefaultBackgroundColor=MiraWindow.Canvas } };
        tabs.Add(tab);
        pages.Controls.Add(tab.View);
        if (selected!=null) tab.View.SendToBack();
        try {
            await tab.View.EnsureCoreWebView2Async(environment);
            if (IsDisposed || ending) throw new ObjectDisposedException("browser");
            Configure(tab);
            tab.Layout=new BrowserViewport.Page(tab.View);
            await LayoutPage(tab);
            await tab.Core.CallDevToolsProtocolMethodAsync("Page.setInterceptFileChooserDialog","{\"enabled\":true}");
            if (ending || allowed!=null && !allowed()) throw new InvalidOperationException();
            tab.Ready=true;
            SelectTab(tab);
            if (url != "about:blank") tab.Navigate(url);
            return tab;
        } catch {
            if (selected!=tab && tabs.Remove(tab)) { pages.Controls.Remove(tab.View); tab.View.Dispose(); }
            throw;
        }
    }
    private void Configure(Tab tab)
    {
        var core = tab.Core;
        securityPrompt.Start(core.BrowserProcessId);
        files.Listen(core);
        tab.View.KeyDown += LocalKey;
        tab.View.GotFocus+=delegate { if(selected==tab) ClaimFocusedPanel(); };
        var settings = core.Settings;
        settings.IsWebMessageEnabled = false;
        settings.AreHostObjectsAllowed = false;
        settings.AreDevToolsEnabled = false;
        settings.AreDefaultContextMenusEnabled = true;
        core.ContextMenuRequested+=delegate(object sender,CoreWebView2ContextMenuRequestedEventArgs args) {
            string doc=tab.Document,grant=PresentationEpoch;
            Func<bool> allowed=()=>human && writable && LocalPage && !ending && !RemoteFileInput && selected==tab &&
                grant!=null && PresentationEpoch==grant && tab.Document==doc && BrowserSurfacePipe.Root(pages.Handle)==BrowserTaskbar.GetForegroundWindow();
            contextMenu.Show(tab.View,args,allowed,delegate(string action,string link) {
                var operation=new Data{{"action",action}};
                if(action=="open") operation.Add("url",link); else operation.Add("tabId",tab.Id);
                BeginInvoke((Action)delegate {if(allowed()) LocalCommand(operation);});
            });
        };
        settings.AreBrowserAcceleratorKeysEnabled = false;
        settings.IsPasswordAutosaveEnabled = false;
        settings.IsGeneralAutofillEnabled = false;
        settings.IsBuiltInErrorPageEnabled = false;
        settings.AreDefaultScriptDialogsEnabled = false;
        settings.IsZoomControlEnabled = false;
        core.NavigationStarting += delegate(object sender, CoreWebView2NavigationStartingEventArgs e) {
            if (e.Uri != "about:blank" && !BrowserRuntime.Website(e.Uri)) { e.Cancel = true; return; }
            tab.ExpectDocument(); tab.Navigation=e.NavigationId;
            tab.Document = Guid.NewGuid().ToString();
            if (tab == selected) InvalidateDocument();
        };
        core.DOMContentLoaded += delegate(object sender,CoreWebView2DOMContentLoadedEventArgs e) { tab.Loaded(e.NavigationId); };
        core.NavigationCompleted += delegate(object sender,CoreWebView2NavigationCompletedEventArgs e) { tab.Loaded(e.NavigationId); };
        core.SourceChanged += delegate { tab.Document = Guid.NewGuid().ToString(); if (tab == selected) InvalidateDocument(); RefreshChrome(); };
        core.DocumentTitleChanged += delegate { RefreshChrome(); };
        core.HistoryChanged += delegate { if (tab==selected) RefreshChrome(); };
        core.FrameNavigationStarting += delegate(object sender, CoreWebView2NavigationStartingEventArgs e) {
            if (e.Uri != "about:blank" && e.Uri != "about:srcdoc" && !BrowserRuntime.Website(e.Uri)) e.Cancel = true;
        };
        core.AddWebResourceRequestedFilter("*",CoreWebView2WebResourceContext.All,CoreWebView2WebResourceRequestSourceKinds.All);
        core.WebResourceRequested += delegate(object sender, CoreWebView2WebResourceRequestedEventArgs e) {
            if (!BrowserRuntime.PageResource(e.Request.Uri))
                e.Response = environment.CreateWebResourceResponse(null,403,"Forbidden","");
        };
        core.NewWindowRequested += async delegate(object sender, CoreWebView2NewWindowRequestedEventArgs e) {
            e.Handled = true;
            if (!e.IsUserInitiated || !BrowserRuntime.Website(e.Uri) || tabs.Count >= 8 || changingTabs || files.Busy || selected!=tab) return;
            var initiator=human;
            using (var deferral = e.GetDeferral()) {
                changingTabs=true;
                try { var popup = await Add("about:blank",()=>human==initiator && selected==tab); e.NewWindow = popup.Core; }
                catch (InvalidOperationException) { }
                catch (System.Runtime.InteropServices.COMException) { }
                finally { changingTabs=false; RefreshChrome(); deferral.Complete(); }
            }
        };
        core.WindowCloseRequested += delegate { if (!changingTabs && !files.Busy && tabs.Count(t=>t.Ready)>1) Remove(tab); };
        core.DownloadStarting += delegate(object sender, CoreWebView2DownloadStartingEventArgs e) { ChooseDownload(tab,e); };
        core.LaunchingExternalUriScheme += delegate(object sender, CoreWebView2LaunchingExternalUriSchemeEventArgs e) { e.Cancel = true; };
        core.PermissionRequested += delegate(object sender, CoreWebView2PermissionRequestedEventArgs e) { e.State = CoreWebView2PermissionState.Deny; };
        core.BasicAuthenticationRequested += delegate(object sender, CoreWebView2BasicAuthenticationRequestedEventArgs e) { e.Cancel = true; };
        core.ClientCertificateRequested += delegate(object sender, CoreWebView2ClientCertificateRequestedEventArgs e) { e.Cancel = true; e.Handled = true; };
        core.SaveAsUIShowing += delegate(object sender, CoreWebView2SaveAsUIShowingEventArgs e) { e.Cancel = true; };
        core.ScreenCaptureStarting += delegate(object sender, CoreWebView2ScreenCaptureStartingEventArgs e) { e.Cancel = true; };
        core.ServerCertificateErrorDetected += delegate(object sender, CoreWebView2ServerCertificateErrorDetectedEventArgs e) { e.Action = CoreWebView2ServerCertificateErrorAction.Cancel; };
        core.ProcessFailed += delegate { EndSession(); };
    }
    private void Remove(Tab tab)
    {
        tabs.Remove(tab);
        if (selected == tab) SelectTab(tabs.Last(t=>t.Ready));
        pages.Controls.Remove(tab.View);
        tab.View.Dispose();
        RefreshChrome();
    }
    private async Task TabCommand(Data cmd)
    {
        var action = BrowserProtocol.Str(cmd,"action",16);
        if (action == "list") return;
        if (action == "viewport" || changingTabs) throw new InvalidOperationException();
        if (action == "open") {
            changingTabs=true;
            RefreshChrome();
            var initiator=human;
            try { await Add(cmd.ContainsKey("url") ? BrowserProtocol.Str(cmd,"url",2048) : "about:blank",()=>human==initiator); }
            finally { changingTabs=false; RefreshChrome(); }
            return;
        }
        string id = BrowserProtocol.Str(cmd,"tabId",36);
        var tab = tabs.Find(t => t.Id == id);
        if (tab == null) throw new InvalidOperationException();
        if (action == "select") { SelectTab(tab); return; }
        if (action == "close") { if (tabs.Count > 1) Remove(tab); return; }
        if (tab != selected) throw new InvalidOperationException();
        if (action == "back" && tab.Core.CanGoBack) { tab.ExpectDocument(); tab.Core.GoBack(); }
        else if (action == "forward" && tab.Core.CanGoForward) { tab.ExpectDocument(); tab.Core.GoForward(); }
        else if (action == "reload") { tab.ExpectDocument(); tab.Core.Reload(); }
        else if (action == "navigate") {
            string url = BrowserProtocol.Str(cmd,"url",2048);
            if (!BrowserRuntime.Website(url)) throw new InvalidDataException();
            tab.Navigate(url);
        } else throw new InvalidOperationException();
        InvalidateObservation();
    }
    private object Workspace()
    {
        return new { detached = foreground, selectedId = selected.Id, viewport=viewport.Value, canGoBack = selected.Core.CanGoBack, canGoForward = selected.Core.CanGoForward,
            items = tabs.Where(t => t.Ready).Select(t => new {
                id = t.Id, url = BrowserRuntime.Website(t.Core.Source) ? t.Core.Source : null,
                title = BrowserRuntime.Website(t.Core.Source) ? Short(t.Core.DocumentTitle,2048) : ""
            }).ToArray() };
    }
    private static string Short(string value, int limit) { return value == null ? "" : value.Substring(0, Math.Min(value.Length,limit)); }
    private async Task<object> TryInputPreview(Data feedback)
    {
        try { return await Preview(feedback); }
        catch { return null; }
        finally { inputPreviewPending=false; }
    }
    private async Task<object> Preview(Data options)
    {
        // Browser UI can temporarily delay capture. An observation must not stall the command pipe.
        var capture=previewReading;
        if (capture==null) {
            capture=ReadPage(false);
            previewReading=capture;
        }
        if (!capture.IsCompleted && await Task.WhenAny(capture,Task.Delay(450))!=capture) {
            if (latePreview!=capture) ForgetLatePreview(capture);
            return new { pending=true,tabId=selected.Id,documentId=selected.Document,securityPrompt=human && securityPrompt.Pending };
        }
        if (previewReading==capture) previewReading=null;
        var view = (await capture).Image;
        if (view.tabId!=selected.Id || view.documentId!=selected.Document)
            return new { pending=true,tabId=selected.Id,documentId=selected.Document,securityPrompt=human && securityPrompt.Pending };
        bool waiting = human && securityPrompt.Pending;
        object previous;
        if (!options.TryGetValue("previousFrame", out previous)) {
            if (waiting) return new { view.data, view.mediaType, view.width, view.height, view.tabId, view.documentId, securityPrompt = true };
            return view;
        }

        // Keep only the fingerprint and document identity between polls.
        bool same = previewDigest != null && view.Digest == previewDigest &&
            view.tabId == previewTab && view.documentId == previewDocument;
        if (!same) {
            previewId = Guid.NewGuid().ToString();
            previewDigest = view.Digest;
            previewDocument = view.documentId;
            previewTab = view.tabId;
        }
        if (same && Object.Equals(previous, previewId))
            return new { unchanged = true, frameId = previewId, view.tabId, view.documentId, securityPrompt = waiting };
        return new { frameId = previewId, view.data, view.mediaType, view.width, view.height, view.tabId, view.documentId, securityPrompt = waiting };
    }
    private Task<Reading> latePreview;
    private async void ForgetLatePreview(Task<Reading> capture)
    {
        latePreview=capture;
        try {
            await capture;
            // A polling viewer can collect the completed capture once. Expire it if the viewer left.
            await Task.Delay(1000);
        } catch { }
        finally {
            if (previewReading==capture) previewReading=null;
            if (latePreview==capture) latePreview=null;
        }
    }
    private sealed class Frame
    {
        internal string Digest;
        public string data { get; set; }
        public string mediaType { get { return "image/jpeg"; } }
        public int width { get; set; }
        public int height { get; set; }
        public string tabId { get; set; }
        public string documentId { get; set; }
    }
    private sealed class Reading
    {
        internal Frame Image;
        internal string Outline;
        internal bool Stable;
    }
    private void SetLocalPreview(Image image)
    {
        var old=localPreview.Image;
        localPreview.Image=image;
        if(old!=null) old.Dispose();
    }
    private void ShowLocalPreview(Tab tab,string document,Image image)
    {
        if(!localPreview.Visible || !LocalPage || !human || nativePanelOwner || selected!=tab || tab.Document!=document || tab.Loading!=null || ending) return;
        double scale=Math.Min(1,Math.Min((double)localPreview.ClientSize.Width/image.Width,(double)localPreview.ClientSize.Height/image.Height));
        if(scale<=0) return;
        SetLocalPreview(new Bitmap(image,new Size(Math.Max(1,(int)Math.Round(image.Width*scale)),Math.Max(1,(int)Math.Round(image.Height*scale)))));
        localPreviewAge.Restart();
    }
    private async void RefreshLocalPreview(object sender,EventArgs args)
    {
        // Reuse streamed frames whenever possible. A local window still updates
        // after its remote observer leaves, until the local operator takes control.
        if(readingLocalPreview || previewReading!=null || !localPreview.Visible || !human || !LocalPage ||
            (localPreview.Image!=null && localPreviewAge.ElapsedMilliseconds<450)) return;
        var tab=selected;
        if(tab==null || tab.Loading!=null) return;
        string doc=tab.Document;
        readingLocalPreview=true;
        try {
            using(var capture=new MemoryStream()) {
                await tab.Core.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Jpeg,capture);
                capture.Position=0;
                using(var image=Image.FromStream(capture)) ShowLocalPreview(tab,doc,image);
            }
        } catch(Exception) { /* A navigation or handoff can end this frame. */ }
        finally { readingLocalPreview=false; }
    }
    private async Task<Frame> CapturePage(Tab tab,string document)
    {
        // Read the painted page. DevTools' screenshot path temporarily resizes an
        // emulated surface, which is visible when this same WebView is mounted locally.
        using (var capture=new MemoryStream()) {
            await tab.Core.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Jpeg,capture);
            capture.Position=0;
            using (var image=Image.FromStream(capture)) {
                ShowLocalPreview(tab,document,image);
                const int limit=3*1024*1024/4*3; // 3 MiB after base64 encoding.
                if (capture.Length<=limit) return EncodeFrame(tab,document,capture,image.Size);
                // Retain the requested pixel dimensions whenever they fit the transfer budget.
                var codec=System.Drawing.Imaging.ImageCodecInfo.GetImageEncoders().First(c=>c.MimeType=="image/jpeg");
                using(var parameters=new System.Drawing.Imaging.EncoderParameters(1))
                using(var compressed=new MemoryStream()) {
                    parameters.Param[0]=new System.Drawing.Imaging.EncoderParameter(System.Drawing.Imaging.Encoder.Quality,55L);
                    image.Save(compressed,codec,parameters);
                    if(compressed.Length<=limit) return EncodeFrame(tab,document,compressed,image.Size);
                }
                double ratio=Math.Min(1,Math.Sqrt((double)limit/capture.Length)*0.9);
                var size=new Size(Math.Max(1,(int)(image.Width*ratio)),Math.Max(1,(int)(image.Height*ratio)));
                using (var reduced=new Bitmap(image,size))
                using (var encoded=new MemoryStream()) {
                    reduced.Save(encoded,System.Drawing.Imaging.ImageFormat.Jpeg);
                    if(encoded.Length>limit) throw new InvalidDataException();
                    return EncodeFrame(tab,document,encoded,size);
                }
            }
        }
    }
    private static Frame EncodeFrame(Tab tab,string document,MemoryStream jpeg,Size size)
    {
        var bytes=jpeg.GetBuffer();
        int length=checked((int)jpeg.Length);
        using (var hash=SHA256.Create()) return new Frame {
            data=Convert.ToBase64String(bytes,0,length),Digest=Convert.ToBase64String(hash.ComputeHash(bytes,0,length)),
            tabId=tab.Id,documentId=document,width=size.Width,height=size.Height
        };
    }
    private static readonly Lazy<string> loadingPixels=new Lazy<string>(delegate {
        using (var bitmap=new Bitmap(640,400))
        using (var graphics=Graphics.FromImage(bitmap))
        using (var stream=new MemoryStream()) {
            graphics.Clear(Color.FromArgb(18,22,29));
            using (var brush=new SolidBrush(Color.Gainsboro))
                graphics.DrawString("Loading page…",SystemFonts.MessageBoxFont,brush,20,20);
            bitmap.Save(stream,System.Drawing.Imaging.ImageFormat.Jpeg);
            return Convert.ToBase64String(stream.ToArray());
        }
    });
    private async Task<Reading> ReadPage(bool outline)
    {
        // Reading can straddle a redirect, tab close or client-side navigation. Retry only
        // the capture. Each candidate is bound to one renderer, tab and document generation.
        var clock=Stopwatch.StartNew();
        while (clock.ElapsedMilliseconds<1800) {
            if (ending || IsDisposed) throw new ObjectDisposedException("browser");
            var tab=selected;
            if (tab.Loading!=null) await Task.WhenAny(tab.Loading.Task,Task.Delay(400));
            if (tab!=selected) continue;
            string doc=tab.Document;
            var current=input;
            try {
                await LayoutPage(tab);
                var frame=await CapturePage(tab,doc);
                string page="";
                if (outline && tab==selected && doc==tab.Document) {
                    try { page=await current.Outline(human && files.Uploads,files.Downloads); }
                    catch { current.Reset(); }
                }
                if (tab==selected && doc==tab.Document && !ending) {
                    current.Frame(frame.width,frame.height);
                    return new Reading {Image=frame,Outline=page,Stable=true};
                }
            } catch (Exception) { if (ending || IsDisposed) throw; }
            await Task.Delay(32);
        }
        // A continuously navigating tab has no safe input target. A neutral frame with an
        // unassigned document identity keeps the viewer connected without publishing stale pixels.
        return LoadingPage();
    }
    private Reading LoadingPage()
    {
        var frame=new Frame {data=loadingPixels.Value,tabId=selected.Id,documentId=Guid.NewGuid().ToString(),width=640,height=400};
        return new Reading {Image=frame,Outline="The page is navigating.",Stable=false};
    }
    private async Task<object> Observe()
    {
        var snapshot=await ReadPage(true);
        if (snapshot.Stable && (selected.Document!=snapshot.Image.documentId || selected.Id!=snapshot.Image.tabId)) snapshot=LoadingPage();
        var frame=snapshot.Image;
        if (snapshot.Stable) StartObservation(); else InvalidateObservation();
        string url = BrowserRuntime.Website(selected.Core.Source) ? selected.Core.Source : null;
        return new { observationId = observed ?? Guid.NewGuid().ToString(), title = url == null ? "" : Short(selected.Core.DocumentTitle,2048), url,
            width = frame.width, height = frame.height, tabs = Workspace(), complete = false, outline = snapshot.Outline, refs = !snapshot.Stable || url == null ? new object[0] : input.Refs.ToArray(),
            content = new { content = new[] { new { type = "image", mediaType = frame.mediaType, data = frame.data } } } };
    }
    protected override void OnFormClosed(FormClosedEventArgs e)
    {
        CloseVerification();
        SystemEvents.SessionSwitch -= OnSessionSwitch;
        localPreviewTimer.Dispose();
        SetLocalPreview(null);
        surface.Dispose();
        securityPrompt.Dispose();
        foreach (var tab in tabs) tab.View.Dispose();
        tabs.Clear();
        files.Dispose();
        base.OnFormClosed(e);
        if (temporaryProfile != null) BrowserRuntime.RemoveTemporaryProfile(temporaryProfile);
        if (profileLease != null) profileLease.Dispose();
    }
}
