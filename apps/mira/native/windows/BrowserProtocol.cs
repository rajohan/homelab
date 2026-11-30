using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Homelab.Mira.Computer;

// The companion owns both pipes. Websites never see these messages or get a native bridge.
internal static class BrowserProtocol
{
    // Only trusted local navigation may ask the companion to enqueue work. Replies
    // use a string id, disjoint from the companion's monotonically increasing ids.
    private sealed class NavigationPipe
    {
        private readonly StreamWriter output;
        private readonly SemaphoreSlim writes = new SemaphoreSlim(1,1);
        private string waiting;
        private TaskCompletionSource<string> response;
        private bool closed;

        internal NavigationPipe(StreamWriter stream) { output=stream; }
        internal async Task Write(object value,string navigationId=null)
        {
            await writes.WaitAsync();
            try {
                if (closed) throw new EndOfStreamException();
                if (navigationId!=null && navigationId!=waiting) return;
                await output.WriteLineAsync(Json.Serialize(value));
                await output.FlushAsync();
            } finally { writes.Release(); }
        }
        internal async Task<string> Navigate(string epoch, Dictionary<string,object> command)
        {
            if (closed || waiting!=null) return "unavailable";
            var id=Guid.NewGuid().ToString();
            var reply=new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
            waiting=id; response=reply;
            try {
                SendNavigation(id,epoch,command,reply);
                return await Task.WhenAny(reply.Task,Task.Delay(6000))==reply.Task ? await reply.Task : "unavailable";
            }
            finally { waiting=null; response=null; }
        }
        private async void SendNavigation(string id,string epoch,Dictionary<string,object> command,TaskCompletionSource<string> reply)
        {
            try { await Write(new {id,method="operatorNavigation",@params=new {epoch,commandId=id,command}},id); }
            catch (IOException) { reply.TrySetResult("unavailable"); }
            catch (ObjectDisposedException) { reply.TrySetResult("unavailable"); }
        }
        internal void Receive(Dictionary<string,object> reply)
        {
            if (waiting==null || !Object.Equals(reply["id"],waiting)) return;
            object payload,status;
            var data=reply.TryGetValue("result",out payload) ? payload as Dictionary<string,object> : null;
            var value=data!=null && data.TryGetValue("status",out status) ? status as string : null;
            object id;
            Guid challenge;
            if (value=="verify" && data.TryGetValue("challengeId",out id) &&
                Guid.TryParseExact(id as string,"D",out challenge)) response.TrySetResult(challenge.ToString("D"));
            else response.TrySetResult(value=="accepted" ? value : "unavailable");
        }
        internal void Close() { closed=true; if (response!=null) response.TrySetResult("unavailable"); }
    }
    internal static readonly JavaScriptSerializer Json = new JavaScriptSerializer {
        MaxJsonLength = 4 * 1024 * 1024, RecursionLimit = 32
    };

    [STAThread]
    private static int Main(string[] args)
    {
        try {
            if (args.Length == 1 && args[0] == "--prune-profiles" && Console.IsInputRedirected) {
                using (var stream = Console.OpenStandardInput())
                using (var line = new MemoryStream()) {
                    for (int b; (b = stream.ReadByte()) >= 0 && b != 10; ) {
                        if (line.Length >= 4096) return 1;
                        line.WriteByte((byte)b);
                    }
                    BrowserRuntime.Prune(Map(Json.DeserializeObject(new UTF8Encoding(false,true).GetString(line.ToArray()))));
                }
                return 0;
            }
            NativeWindows.ReadyDesktop();
            if (args.Length == 1 && args[0] == "--available")
                return BrowserRuntime.Available() ? 0 : 1;
            if (args.Length != 0 || !Console.IsInputRedirected || !Console.IsOutputRedirected)
                return 1;
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            using (var lease = InstallationLease.Open(InstallationLease.DirectoryPath, false))
            using (var form = new BrowserWindow()) {
                form.Shown += async delegate {
                    try { await Serve(form); }
                    catch { Environment.ExitCode = 1; }
                    finally { form.EndSession(); }
                };
                Application.Run(form);
            }
            return Environment.ExitCode;
        } catch { return 1; }
    }

    private static async Task Serve(BrowserWindow browser)
    {
        using (var input = Console.OpenStandardInput())
        using (var output = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false))) {
            var pipe=new NavigationPipe(output);
            browser.QueueLocalNavigation=pipe.Navigate;
            try { await ReadRequests(browser,input,pipe); }
            finally { browser.QueueLocalNavigation=null; pipe.Close(); }
        }
    }
    private static async Task ReadRequests(BrowserWindow browser,Stream input,NavigationPipe pipe)
    {
            var bytes = new byte[8192];
            var utf8 = new UTF8Encoding(false, true);
            long lastId = 0;
            using (var line = new MemoryStream()) {
                while (true) {
                    int count = await input.ReadAsync(bytes, 0, bytes.Length);
                    if (count == 0) return;
                    for (int i = 0; i < count; i++) {
                        if (bytes[i] != 10) {
                            if (line.Length >= BrowserFiles.Chunk / 3 * 4 + 1024) throw new InvalidDataException();
                            line.WriteByte(bytes[i]);
                            continue;
                        }
                        var request = Map(Json.DeserializeObject(utf8.GetString(line.ToArray())));
                        if (!request.ContainsKey("method")) {
                            if (line.Length>512 || !(request["id"] is string)) throw new InvalidDataException();
                            line.SetLength(0);
                            pipe.Receive(request);
                            continue;
                        }
                        string method = Str(request,"method",32);
                        if (line.Length>65536 && method!="uploadPart") throw new InvalidDataException();
                        line.SetLength(0);
                        long id = Convert.ToInt64(request["id"], CultureInfo.InvariantCulture);
                        if (id <= lastId) throw new InvalidDataException();
                        lastId = id;
                        object reply;
                        try {
                            var result = await browser.Dispatch(method, Map(request["params"]));
                            reply = new { id, result };
                        } catch {
                            reply = new { id, error = new { code = -32602, message = "Browser action unavailable." } };
                        }
                        if (browser.IsDisposed) return;
                        await pipe.Write(reply);
                    }
                }
            }
    }

    internal static Dictionary<string, object> Map(object data)
    {
        var map = data as Dictionary<string, object>;
        if (map == null) throw new InvalidDataException();
        return map;
    }
    internal static string Str(Dictionary<string, object> data, string key, int max)
    {
        object value;
        if (!data.TryGetValue(key, out value) || !(value is string) ||
            ((string)value).Length > max || ((string)value).IndexOf('\0') >= 0)
            throw new InvalidDataException();
        return (string)value;
    }
    internal static int Int(Dictionary<string, object> data, string key, int min, int max)
    {
        object value;
        if (!data.TryGetValue(key, out value) || !(value is int) || (int)value < min || (int)value > max)
            throw new InvalidDataException();
        return (int)value;
    }
    internal static bool Bool(Dictionary<string, object> data, string key)
    {
        object value;
        if (!data.TryGetValue(key, out value) || !(value is bool)) throw new InvalidDataException();
        return (bool)value;
    }
}
