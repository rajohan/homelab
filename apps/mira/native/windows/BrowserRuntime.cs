using System;
using System.IO;
using System.Collections.Generic;
using System.Linq;
using System.Net;
using System.Text;
using Microsoft.Web.WebView2.Core;

internal static class BrowserRuntime
{
    internal static string Engine
    {
        get {
            string local = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "browser-runtime");
            if (Directory.Exists(local)) return local;
            // Installer shares this immutable engine between Homelab versions using the same pin.
            return Path.GetFullPath(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "..", "..", "browser-engines", BrowserBuild.RuntimeVersion));
        }
    }
    internal static bool Available()
    {
        string version = CoreWebView2Environment.GetAvailableBrowserVersionString(Engine);
        return version == BrowserBuild.RuntimeVersion;
    }
    internal static async System.Threading.Tasks.Task<CoreWebView2Environment> Open(string profile)
    {
        if (!Available()) throw new InvalidOperationException("The signed Homelab browser runtime is unavailable.");
        string policy;
        using (var reader = new StreamReader(typeof(BrowserRuntime).Assembly.GetManifestResourceStream("network.pac")))
            policy = reader.ReadToEnd();
        var pac = "data:application/x-ns-proxy-autoconfig;base64," + Convert.ToBase64String(Encoding.UTF8.GetBytes(policy));
        var options = new CoreWebView2EnvironmentOptions();
        options.AllowSingleSignOnUsingOSPrimaryAccount = false;
        options.AreBrowserExtensionsEnabled = false;
        options.ExclusiveUserDataFolderAccess = true;
        options.AdditionalBrowserArguments = "--proxy-pac-url=" + pac +
            " --disable-quic --force-webrtc-ip-handling-policy=disable_non_proxied_udp" +
            " --auth-server-allowlist=blocked.invalid --auth-negotiate-delegate-allowlist=blocked.invalid" +
            " --auth-schemes=basic,digest --disable-background-networking";
        return await CoreWebView2Environment.CreateAsync(Engine, profile, options);
    }
    internal static bool Website(string value)
    {
        Uri uri;
        if (value == null || value.Length > 2048 || value.Any(c => Char.IsControl(c) || Char.IsWhiteSpace(c) || c == '\\') ||
            !Uri.TryCreate(value, UriKind.Absolute, out uri) ||
            (uri.Scheme != "https" && uri.Scheme != "http") || uri.UserInfo.Length != 0 || uri.IsLoopback ||
            uri.Port == 53 || uri.Port == 2375 || uri.Port == 2376) return false;
        var host = uri.IdnHost.TrimEnd('.').ToLowerInvariant();
        // Chromium sends loopback, link-local and unspecified literals directly without consulting PAC.
        if (host == "localhost" || host == "loopback" || host.EndsWith(".localhost", StringComparison.Ordinal) ||
            host == "metadata.google.internal") return false;
        IPAddress ip;
        if (!IPAddress.TryParse(host, out ip)) return true;
        if (ip.IsIPv4MappedToIPv6) return false;
        byte[] bytes = ip.GetAddressBytes();
        if (bytes.Length == 4) return bytes[0] != 0 && bytes[0] != 127 && (bytes[0] != 169 || bytes[1] != 254);
        return !ip.Equals(IPAddress.IPv6Any) && !ip.Equals(IPAddress.IPv6Loopback) && !ip.IsIPv6LinkLocal;
    }
    internal static bool PageResource(string value)
    {
        if (value.StartsWith("wss://",StringComparison.OrdinalIgnoreCase)) return Website("https://" + value.Substring(6));
        if (value.StartsWith("ws://",StringComparison.OrdinalIgnoreCase)) return Website("http://" + value.Substring(5));
        return Website(value) || value.StartsWith("data:",StringComparison.OrdinalIgnoreCase) ||
            value.StartsWith("blob:",StringComparison.OrdinalIgnoreCase) || value == "about:blank" || value == "about:srcdoc";
    }
    internal static void CheckDirectory(string directory)
    {
        for (var parent = new DirectoryInfo(directory); parent != null; parent = parent.Parent)
            if (parent.Exists && (parent.Attributes & FileAttributes.ReparsePoint) != 0) throw new IOException();
        Directory.CreateDirectory(directory);
    }
    internal static void RemoveTemporaryProfile(string directory)
    {
        // Views can release their file handles shortly after Dispose. Never follow a junction.
        for (int i = 0; i < 16; i++) {
            try { RemoveChildren(new DirectoryInfo(directory)); return; }
            catch (IOException) { System.Threading.Thread.Sleep(100); }
            catch (UnauthorizedAccessException) { return; }
        }
    }
    internal static string ProfileRoot { get { return Path.Combine(InstallationLease.DirectoryPath,"BrowserProfiles"); } }
    internal static FileStream LockProfile(string ownerDirectory, string id,bool temporary=false)
    {
        CheckDirectory(ownerDirectory);
        string safe = Guid.ParseExact(id,"D").ToString();
        string file = Path.Combine(ownerDirectory,safe + ".lock");
        if (File.Exists(file) && (File.GetAttributes(file) & FileAttributes.ReparsePoint) != 0) throw new IOException();
        return new FileStream(file,FileMode.OpenOrCreate,FileAccess.ReadWrite,FileShare.None,4096,temporary?FileOptions.DeleteOnClose:FileOptions.None);
    }
    internal static void Prune(Dictionary<string,object> request)
    {
        string owner = Guid.ParseExact(BrowserProtocol.Str(request,"ownerId",36),"D").ToString();
        var ids = request["profileIds"] as object[];
        if (ids == null || ids.Length > 4) throw new InvalidDataException();
        var keep = new HashSet<string>(ids.Select(s => Guid.ParseExact(s as string,"D").ToString()), StringComparer.OrdinalIgnoreCase);
        var root = Path.Combine(ProfileRoot,"saved",owner);
        if (!Directory.Exists(root)) return;
        CheckDirectory(root);
        foreach (var directory in new DirectoryInfo(root).EnumerateDirectories()) {
            Guid id;
            if (!Guid.TryParseExact(directory.Name,"D",out id) || keep.Contains(directory.Name) ||
                (directory.Attributes & FileAttributes.ReparsePoint) != 0) continue;
            FileStream hold;
            try { hold = LockProfile(root,directory.Name); }
            catch (IOException) { continue; }
            using (hold) { RemoveChildren(directory); }
        }
    }
    private static void RemoveChildren(DirectoryInfo directory)
    {
        if (!directory.Exists) return;
        if ((directory.Attributes & FileAttributes.ReparsePoint) == 0) {
            foreach (var item in directory.EnumerateFileSystemInfos()) {
                var child = item as DirectoryInfo;
                if (child == null) item.Delete(); else RemoveChildren(child);
            }
        }
        directory.Delete();
    }
}
