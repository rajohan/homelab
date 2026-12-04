// The Windows browser has no listening proxy. Refusals route to a reserved, unresolvable name.
// A PAC evaluation also covers WebSockets, redirects, DNS aliases and worker requests.
var pinned = Object.create(null);
var entries = 0;
function FindProxyForURL(url, hostname) {
    var deny = "PROXY blocked.invalid:9";
    var host = hostname.toLowerCase().replace(/\.$/, "");
    if (
        !/^(https?|wss?):\/\//i.test(url) ||
        host === "localhost" ||
        dnsDomainIs(host, ".localhost") ||
        /^(?:https?|wss?):\/\/(?:\[[^\]]+\]|[^/:]+):(?:53|2375|2376)(?:\/|$)/i.test(url)
    )
        return deny;
    var answers = dnsResolveEx(host);
    if (!answers) return deny;
    var ips = answers.split(";").sort();
    var home =
        host === "auth.rajohan.no" ||
        host === "home.rajohan.no" ||
        dnsDomainIs(host, ".home.rajohan.no");
    var denied = [
        "0.0.0.0/8",
        "127.0.0.0/8",
        "169.254.0.0/16",
        "192.0.0.0/24",
        "192.0.2.0/24",
        "192.88.99.0/24",
        "198.18.0.0/15",
        "198.51.100.0/24",
        "203.0.113.0/24",
        "224.0.0.0/4",
        "240.0.0.0/4",
        "::/96",
        "::ffff:0:0/96",
        "64:ff9b::/96",
        "64:ff9b:1::/48",
        "100::/64",
        "fe80::/10",
        "ff00::/8",
        "2001::/23",
        "2001:db8::/32",
        "2002::/16",
        "3fff::/20",
    ];
    for (var i = 0; i < ips.length; i++) {
        var ip = ips[i];
        if (
            !ip ||
            denied.some(function (block) {
                return (
                    ip.indexOf(":") >= 0 === block.indexOf(":") >= 0 &&
                    isInNetEx(ip, block)
                );
            })
        )
            return deny;
        if (
            !home &&
            [
                "10.0.0.0/8",
                "100.64.0.0/10",
                "172.16.0.0/12",
                "192.168.0.0/16",
                "fc00::/7",
            ].some(function (block) {
                return (
                    ip.indexOf(":") >= 0 === block.indexOf(":") >= 0 &&
                    isInNetEx(ip, block)
                );
            })
        )
            return deny;
    }
    var set = ips.join(";");
    if (pinned[host] !== undefined) {
        if (pinned[host] !== set) return deny;
    } else {
        if (++entries > 2048) return deny;
        pinned[host] = set;
    }
    return "DIRECT";
}
