using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Microsoft.Web.WebView2.Core;
using Data = System.Collections.Generic.Dictionary<string,object>;

// File selection is bound to a top-level document and a single operator observation.
// The worker accepts only dashboard bytes or a same-origin link. All Chromium scripts
// below are shared with the server browser and run in an isolated world.
internal sealed class BrowserFiles : IDisposable
{
    internal const int Limit = 25 * 1024 * 1024, Chunk = 192 * 1024;
    internal sealed class Target
    {
        internal int Node;
        internal bool Upload;
        internal bool ChatDocument, ToChat;
        internal string Href, Field, Label, Name, Origin, Recipient;
        internal CoreWebView2 Core;
        internal Func<bool> Current;
        internal void Check() { if (!Current()) throw new InvalidOperationException("File target changed."); }
    }
    private sealed class Pending
    {
        internal Target Target;
        internal byte[] Bytes;
        internal int Offset;
        internal string Name, Digest;
    }
    private static readonly Data scripts = ReadScripts();
    private static Data ReadScripts()
    {
        using (var reader = new StreamReader(typeof(BrowserFiles).Assembly.GetManifestResourceStream("browser-files.json")))
            return BrowserProtocol.Map(BrowserProtocol.Json.DeserializeObject(reader.ReadToEnd()));
    }
    private static async Task<Data> Call(CoreWebView2 core, string method, object args, bool file=false)
    {
        var raw = await core.CallDevToolsProtocolMethodAsync(method,BrowserProtocol.Json.Serialize(args));
        var reader = file ? new JavaScriptSerializer { MaxJsonLength = ((Limit+2)/3)*4 + 4096, RecursionLimit=16 } : BrowserProtocol.Json;
        return BrowserProtocol.Map(reader.DeserializeObject(raw));
    }
    private static object Value(object value) { return new {value}; }
    private static Data Result(Data reply)
    {
        if (reply.ContainsKey("exceptionDetails")) throw new InvalidOperationException("Page file control changed.");
        return BrowserProtocol.Map(reply["result"]);
    }
    private static async Task<string> Top(CoreWebView2 core)
    {
        var tree = BrowserProtocol.Map((await Call(core,"Page.getFrameTree",new{}))["frameTree"]);
        return (string)BrowserProtocol.Map(tree["frame"])["id"];
    }
    private static async Task<int> World(CoreWebView2 core, string frame)
    {
        return (int)(await Call(core,"Page.createIsolatedWorld",new {frameId=frame, worldName="homelab-browser-files"}))["executionContextId"];
    }
    private static async Task<string> Resolve(CoreWebView2 core,int node,int context,string group)
    {
        var item=BrowserProtocol.Map((await Call(core,"DOM.resolveNode",new {backendNodeId=node,executionContextId=context,objectGroup=group}))["object"]);
        return (string)item["objectId"];
    }
    private static async Task<T> WithGroup<T>(CoreWebView2 core,string group,Func<Task<T>> action)
    {
        T result=default(T); Exception failure=null;
        try { result=await action(); } catch (Exception e) { failure=e; }
        try { await Call(core,"Runtime.releaseObjectGroup",new {objectGroup=group}); } catch { }
        if (failure!=null) throw new InvalidOperationException("File control changed.",failure);
        return result;
    }
    private static string Digest(byte[] data)
    {
        using (var hash=SHA256.Create()) return BitConverter.ToString(hash.ComputeHash(data)).Replace("-","").ToLowerInvariant();
    }
    private readonly string staging=Path.Combine(InstallationLease.DirectoryPath,"BrowserTransfers",Guid.NewGuid().ToString());
    private FileStream stagingLease;
    private int uploadCount,uploadBytes,downloadCount,downloadBytes;
    private Pending pending;
    private CoreWebView2 armed;
    private string frame, epoch, document, downloadUrl, downloadName;
    private long downloadAt, chooserAt;
    private long refreshed;
    private bool remoteDownloads=true;
    internal bool RemoteDownloads { set { if(remoteDownloads!=value) { remoteDownloads=value; refreshed=0; } } }
    private int context, chooser;
    internal bool Uploads, Downloads;
    internal bool Busy { get { return pending != null; } }
    internal bool ChatDownloadPending {get{return pending!=null&&pending.Target.ChatDocument;}}
    internal bool AllowsWhileBusy(string method,Data args)
    {
        if (!Busy || method=="preview" || method=="control" || method=="fileGesture" ||
            (method=="workspace" && !args.ContainsKey("input"))) return true;
        return pending.Target.Upload ? method=="uploadPart" || method=="uploadFinish" : method=="downloadPart" || method=="downloadFinish";
    }
    internal static Task RecoverStaging()
    {
        // A killed companion may have left previously assigned bytes on disk. The
        // kernel closes that session's delete-on-close lock even after a hard exit.
        return Task.Run(delegate {
            string root=Path.Combine(InstallationLease.DirectoryPath,"BrowserTransfers");
            if (!Directory.Exists(root)) return;
            BrowserRuntime.CheckDirectory(root);
            foreach (var dir in new DirectoryInfo(root).EnumerateDirectories()) {
                Guid id;
                if (!Guid.TryParseExact(dir.Name,"D",out id) || (dir.Attributes & FileAttributes.ReparsePoint)!=0) continue;
                try {
                    using (BrowserRuntime.LockProfile(root,dir.Name,true)) BrowserRuntime.RemoveTemporaryProfile(dir.FullName);
                } catch (IOException) { /* Another browser session owns these files. */ }
            }
        });
    }
    internal void Listen(CoreWebView2 core)
    {
        core.GetDevToolsProtocolEventReceiver("Page.fileChooserOpened").DevToolsProtocolEventReceived += delegate(object sender,CoreWebView2DevToolsProtocolEventReceivedEventArgs e) {
            if (core!=armed || !Uploads) return;
            var args=BrowserProtocol.Map(BrowserProtocol.Json.DeserializeObject(e.ParameterObjectAsJson));
            object id;
            if (Object.Equals(args["frameId"],frame) && args.TryGetValue("backendNodeId",out id) && id is int) {
                chooser=(int)id; chooserAt=Now();
            }
        };
        core.GetDevToolsProtocolEventReceiver("Page.downloadWillBegin").DevToolsProtocolEventReceived += delegate(object sender,CoreWebView2DevToolsProtocolEventReceivedEventArgs e) {
            if (core!=armed || !Downloads || !remoteDownloads) return;
            var args=BrowserProtocol.Map(BrowserProtocol.Json.DeserializeObject(e.ParameterObjectAsJson));
            if (Object.Equals(args["frameId"],frame)) {
                downloadUrl=args["url"] as string;
                downloadName=args["suggestedFilename"] as string;
                downloadAt=Now();
            }
        };
    }
    private static long Now() { return DateTimeOffset.UtcNow.ToUnixTimeMilliseconds(); }
    internal async Task Disarm()
    {
        var old=armed; var previous=context;
        armed=null; epoch=null; document=null; downloadUrl=null; chooser=0; downloadAt=0; chooserAt=0;
        if (old==null) return;
        try { await Call(old,"Runtime.callFunctionOn",new {executionContextId=previous,functionDeclaration=scripts["sampleBrowserFileGesture"],arguments=new[]{Value(null)},returnByValue=true}); } catch { }
    }
    private async Task<bool> Prepare(CoreWebView2 core,string doc,string nextEpoch)
    {
        if (armed!=core || epoch!=nextEpoch || document!=doc) await Disarm();
        if (nextEpoch==null || core==null || (!Uploads && !Downloads) || Busy) return false;
        if (armed==null) {
            frame=await Top(core); context=await World(core,frame);
            await Call(core,"Page.enable",new{});
            armed=core; document=doc; epoch=nextEpoch; refreshed=0;
        }
        return true;
    }
    internal async Task Arm(CoreWebView2 core,string doc,string nextEpoch)
    {
        if (!await Prepare(core,doc,nextEpoch) || Now()-refreshed<700) return;
        await Call(core,"Runtime.callFunctionOn",new {executionContextId=context,functionDeclaration=scripts["sampleBrowserFileGesture"],
            arguments=new[]{Value(epoch),Value(Uploads),Value(Downloads && remoteDownloads),Value(null),Value(null),Value(0),Value(null),Value(0),Value(true)},returnByValue=true});
        refreshed=Now();
    }
    internal async Task SetChatPicker(CoreWebView2 core,string doc,string grant,bool enabled)
    {
        if(core!=armed || document!=doc || epoch!=grant || !Downloads) return;
        await Call(core,"Runtime.callFunctionOn",new {executionContextId=context,
            functionDeclaration="function(enable){const s=globalThis.miraFileListener;if(s)s.chatPickerUntil=enable?performance.now()+30000:0}",
            arguments=new[]{Value(enabled)},returnByValue=true});
    }
    internal async Task SetRecipient(CoreWebView2 core,string doc,string grant,string recipient,double? x,double? y)
    {
        if(core!=armed || doc!=document || epoch!=grant || !Downloads) return;
        await Call(core,"Runtime.callFunctionOn",new {executionContextId=context,
            functionDeclaration="function(id,x,y){const s=globalThis.miraFileListener;if(s)s.delivery=id?{recipient:id,x,y,element:x===null?document.activeElement:document.elementFromPoint(x,y),until:performance.now()+250}:null}",
            arguments=new[]{Value(recipient),Value(x),Value(y)},returnByValue=true});
    }
    internal async Task<bool> IsLocalActivation(CoreWebView2 core,string doc,string activeEpoch)
    {
        if(core!=armed || epoch!=activeEpoch || document!=doc || remoteDownloads || !Downloads || Busy) return false;
        var value=Result(await Call(core,"Runtime.callFunctionOn",new {executionContextId=context,
            functionDeclaration="function(){return document.hasFocus() && navigator.userActivation.isActive}",returnByValue=true}));
        return Object.Equals(value["value"],true);
    }
    internal async Task<Target> Sample(CoreWebView2 core,string doc,string nextEpoch)
    {
        if (!await Prepare(core,doc,nextEpoch)) return null;
        const string group="homelab-file-gesture";
        return await WithGroup<Target>(core,group,async delegate {
            object selected=Value(null);
            if (chooser!=0 && Now()-chooserAt<1800) {
                try { selected=new {objectId=await Resolve(core,chooser,context,group)}; } catch { }
            }
            chooser=0;
            bool recent=Now()-downloadAt<6000;
            var reply=Result(await Call(core,"Runtime.callFunctionOn",new {
                executionContextId=context,objectGroup=group,functionDeclaration=scripts["sampleBrowserFileGesture"],
                arguments=new[]{Value(epoch),Value(Uploads),Value(Downloads && remoteDownloads),Value(recent ? downloadUrl : null),
                    Value(recent ? downloadName : null),Value(recent ? downloadAt : 0),selected,Value(chooserAt)}
            }));
            refreshed=Now();
            object value;
            if (!reply.TryGetValue("objectId",out value) || !(value is string)) return null;
            var objectId=(string)value;
            var details=BrowserProtocol.Map(Result(await Call(core,"Runtime.callFunctionOn",new {
                objectId,functionDeclaration="function(){return {kind:this.kind,href:this.href,name:this.name,label:this.label,native:this.native,recipient:this.recipient,destination:this.destination}}",returnByValue=true
            }))["value"]);
            var element=Result(await Call(core,"Runtime.callFunctionOn",new {objectId,objectGroup=group,functionDeclaration="function(){return this.element}"}));
            var node=BrowserProtocol.Map((await Call(core,"DOM.describeNode",new {objectId=element["objectId"]}))["node"]);
            string href=details["href"] as string, name=details["name"] as string;
            if (href!=null && !BrowserRuntime.Website(href)) return null;
            if (String.IsNullOrWhiteSpace(name) && href!=null) name=new Uri(href).Segments.LastOrDefault();
            if (name!=null) {
                name=new string(name.Split('/','\\').Last().Where(c=>!Char.IsControl(c)).ToArray()).Trim();
                if (name.Length>200) name=name.Substring(0,200).TrimEnd();
                if (name.Length==0) name=null;
            }
            downloadUrl=null; downloadAt=0;
            object delivery; Guid peer;
            string recipient=details.TryGetValue("recipient",out delivery) && Guid.TryParseExact(delivery as string,"D",out peer)?peer.ToString():null;
            return new Target {Node=(int)node["backendNodeId"],Upload=Object.Equals(details["kind"],"upload"),Href=href,Recipient=recipient,
                ToChat=details.ContainsKey("destination") && Object.Equals(details["destination"],"chat"),
                Name=name,Label=details["label"] as string ?? "",Field=Object.Equals(details["native"],true)?"chooser":"label"};
        });
    }
    internal async Task<object> Transfer(string method, Data args, Func<Data,bool,Target> consume)
    {
        try {
            switch (method) {
                case "uploadBegin": {
                    if (!Uploads || Busy || uploadCount>=16) throw new InvalidOperationException();
                    var approved=BrowserProtocol.Map(args["file"]);
                    int size=BrowserProtocol.Int(approved,"size",1,Limit-uploadBytes);
                    string digest=BrowserProtocol.Str(approved,"sha256",64);
                    string name=BrowserProtocol.Str(approved,"name",200);
                    if (!Regex.IsMatch(digest,"\\A[0-9a-f]{64}\\z") || String.IsNullOrWhiteSpace(name) ||
                        name.IndexOfAny(Path.GetInvalidFileNameChars())>=0 || name.EndsWith(".") || name.EndsWith(" ") ||
                        Encoding.UTF8.GetByteCount(name)>200 || Regex.IsMatch(name.Split('.')[0].TrimEnd(),@"^(CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|CLOCK\$|COM[0-9¹²³]|LPT[0-9¹²³])$",RegexOptions.IgnoreCase|RegexOptions.CultureInvariant))
                        throw new InvalidDataException();
                    var target=consume(BrowserProtocol.Map(args["input"]),true);
                    pending=new Pending {Target=target,Bytes=new byte[size],Digest=digest,Name=name};
                    uploadCount++; uploadBytes+=size;
                    break;
                }
                case "uploadPart": {
                    var upload=Active(true);
                    int offset=BrowserProtocol.Int(args,"offset",0,Limit);
                    string encoded=BrowserProtocol.Str(args,"data",Chunk / 3 * 4);
                    byte[] bytes=Convert.FromBase64String(encoded);
                    if (offset!=upload.Offset || bytes.Length==0 || bytes.Length>Chunk || offset+bytes.Length>upload.Bytes.Length ||
                        Convert.ToBase64String(bytes)!=encoded) throw new InvalidDataException();
                    Array.Copy(bytes,0,upload.Bytes,offset,bytes.Length); upload.Offset+=bytes.Length;
                    break;
                }
                case "uploadFinish": {
                    var upload=Active(true);
                    if (upload.Offset!=upload.Bytes.Length || Digest(upload.Bytes)!=upload.Digest) throw new InvalidDataException();
                    if (stagingLease==null) stagingLease=BrowserRuntime.LockProfile(Path.GetDirectoryName(staging),Path.GetFileName(staging),true);
                    var dir=Path.Combine(staging,Guid.NewGuid().ToString());
                    BrowserRuntime.CheckDirectory(dir);
                    var file=Path.Combine(dir,upload.Name);
                    using (var stream=new FileStream(file,FileMode.CreateNew,FileAccess.Write,FileShare.None)) stream.Write(upload.Bytes,0,upload.Bytes.Length);
                    await Assign(upload.Target,file);
                    Clear();
                    return new {effect="unverified"};
                }
                case "downloadBegin": {
                    if (!Downloads || Busy || downloadCount>=16 || downloadBytes>=Limit*4) throw new InvalidOperationException();
                    var target=consume(args,false);
                    int cap=Math.Min(Limit,Limit*4-downloadBytes);
                    byte[] bytes=await Fetch(target,cap);
                    target.Check();
                    downloadCount++; downloadBytes+=bytes.Length;
                    pending=new Pending {Target=target,Bytes=bytes};
                    return new {size=bytes.Length,sha256=Digest(bytes)};
                }
                case "downloadPart": {
                    var download=Active(false);
                    int offset=BrowserProtocol.Int(args,"offset",0,Limit);
                    if (offset!=download.Offset || offset>=download.Bytes.Length) throw new InvalidDataException();
                    int length=Math.Min(Chunk,download.Bytes.Length-offset);
                    download.Offset+=length;
                    return new {offset,data=Convert.ToBase64String(download.Bytes,offset,length)};
                }
                case "downloadFinish": {
                    var download=Active(false);
                    if (download.Offset!=download.Bytes.Length) throw new InvalidDataException();
                    Clear(); break;
                }
                default: throw new InvalidDataException();
            }
            return new {accepted=true};
        } catch { Clear(); throw; }
    }
    private Pending Active(bool upload)
    {
        if (pending==null || pending.Target.Upload!=upload) throw new InvalidOperationException();
        pending.Target.Check();
        return pending;
    }
    private static async Task Assign(Target target,string file)
    {
        const string group="homelab-file-transfer";
        var core=target.Core;
        await WithGroup<bool>(core,group,async delegate {
            string objectId=await Resolve(core,target.Node,await World(core,await Top(core)),group);
            var check=Result(await Call(core,"Runtime.callFunctionOn",new {objectId,functionDeclaration=scripts["checkBrowserFileInput"],
                arguments=new[]{Value(target.Origin),Value(target.Field)},returnByValue=true}));
            if (!Object.Equals(check["value"],true)) throw new InvalidOperationException();
            target.Check();
            await Call(core,"DOM.setFileInputFiles",new {objectId,files=new[]{file}});
            return true;
        });
    }
    private static async Task<byte[]> Fetch(Target target,int cap)
    {
        const string group="homelab-file-transfer";
        var core=target.Core;
        return await WithGroup<byte[]>(core,group,async delegate {
            string objectId=await Resolve(core,target.Node,await World(core,await Top(core)),group);
            target.Check();
            var result=Result(await Call(core,"Runtime.callFunctionOn",new {objectId,functionDeclaration=scripts["fetchBrowserFileLink"],
                arguments=new[]{Value(target.Origin),Value(cap),Value(target.Href),Value(target.ChatDocument)},awaitPromise=true,returnByValue=true},true));
            string data=result["value"] as string;
            if (String.IsNullOrEmpty(data) || data.Length>((cap+2)/3)*4) throw new InvalidDataException();
            byte[] bytes=Convert.FromBase64String(data);
            if (bytes.Length==0 || bytes.Length>cap || Convert.ToBase64String(bytes)!=data) throw new InvalidDataException();
            return bytes;
        });
    }
    internal void Clear() { if (pending!=null) { Array.Clear(pending.Bytes,0,pending.Bytes.Length); pending=null; } }
    public void Dispose()
    {
        Clear();
        if (stagingLease!=null) {
            try { BrowserRuntime.RemoveTemporaryProfile(staging); }
            finally { stagingLease.Dispose(); }
        }
    }
}
