using System;
using System.Collections.Generic;
using System.IO;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;

// One small, versioned UI protocol. No filesystem, launcher, credential or input proxy.
internal static class DesktopBridge
{
    internal const string Dashboard = "https://dashboard.home.rajohan.no";
    internal const string Auth = "https://auth.rajohan.no";
    internal static bool SameOrigin(string value, string origin)
    {
        Uri uri;
        return value != null && value.Length <= 8192 && Uri.TryCreate(value, UriKind.Absolute, out uri) &&
            uri.Scheme == "https" && uri.UserInfo == "" && uri.GetLeftPart(UriPartial.Authority) == origin;
    }
    internal static bool ApplicationUrl(string value) { return SameOrigin(value, Dashboard) || SameOrigin(value, Auth); }
    internal static bool ExternalUrl(string value)
    {
        Uri uri;
        return value != null && value.Length <= 8192 && Uri.TryCreate(value, UriKind.Absolute, out uri) &&
            uri.Scheme == "https" && uri.UserInfo == "" && !ApplicationUrl(value);
    }
    internal static Dictionary<string, object> Read(string source, string current, string json)
    {
        if (!SameOrigin(source, Dashboard) || !SameOrigin(current, Dashboard) || json == null || json.Length > 4096) throw new InvalidDataException();
        var serializer = new JavaScriptSerializer { MaxJsonLength = 4096, RecursionLimit = 4 };
        var value = serializer.Deserialize<Dictionary<string, object>>(json);
        if (value == null || value.Count < 4 || value.Count > 11 || !value.ContainsKey("type") || !value.ContainsKey("protocol") || !value.ContainsKey("id") || !value.ContainsKey("action") ||
            !Equals(value["type"], "mira-desktop") || !Equals(value["protocol"], 1) || !(value["id"] is string) ||
            !Regex.IsMatch((string)value["id"], @"\A[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\z")) throw new InvalidDataException();
        string action = value["action"] as string;
        if (DesktopBrowserSurface.IsAction(action)) DesktopBrowserSurface.Validate(value);
        else if (action == "pair") {
            if (value.Count != 5 || !value.ContainsKey("ticket") || !(value["ticket"] is string) ||
                !Regex.IsMatch((string)value["ticket"], @"\Amira_pair_[0-9a-f-]{36}\.[A-Za-z0-9_-]{43}\z")) throw new InvalidDataException();
        } else if (action == "setStartup") {
            if (value.Count != 5 || !value.ContainsKey("enabled") || !(value["enabled"] is bool)) throw new InvalidDataException();
        } else if (value.Count != 4 || (action != "startup" && action != "state" && action != "connect" && action != "stop" && action != "forget" && action != "update")) throw new InvalidDataException();
        return value;
    }
    internal static IEnumerable<string> Replies(string id, DesktopConnection connection, string error = null, bool? startOnLogin = null, bool? browserAttached = null, bool includeCapabilities = false)
    {
        var state = new Dictionary<string, object> {
            {"message", connection.Message}, {"computerId", connection.ComputerId},
            {"busy", connection.Busy}, {"canStart", connection.CanStart}, {"canStop", connection.CanStop}, {"canUpdate", connection.CanOpenUpdate}
        };

        if(browserAttached.HasValue) state.Add("browserAttached",browserAttached.Value);
        if (startOnLogin.HasValue) state.Add("startOnLogin", startOnLogin.Value);
        var serializer = new JavaScriptSerializer();
        var reply = new { type = "mira-desktop", protocol = 1, id, error, state };
        if (includeCapabilities) {
            // 0.34 reads this capability from state. 0.33 sends the same request but
            // ignores the entire reply if it contains an unknown field. Both clients
            // consume only their first matching acknowledgement of this read-only request.
            state.Add("nativeBrowser", true);
            yield return serializer.Serialize(reply);
            state.Remove("nativeBrowser");
        }
        yield return serializer.Serialize(reply);
    }
}
