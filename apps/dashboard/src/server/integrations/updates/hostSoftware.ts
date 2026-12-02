import { type UpdateReport, updateReportSchema } from "@homelab/contracts/updates";
import * as v from "valibot";

import type { UpdateTarget } from "./configuration";
import { observeUpdateTarget } from "./observe";

const program = `import json, re, stat, sys
from pathlib import Path

source = json.load(sys.stdin)["source"]
if not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,99}", source):
    raise ValueError("Invalid inventory source")
timer = Path("/etc/systemd/system/timers.target.wants") / ("homelab-update-inventory@" + source + ".timer")
if not timer.is_symlink():
    # Custom push-only publishers retain their existing observation contract.
    print("null")
    sys.exit(0)
directory = Path("/usr/local/lib/homelab-updates")
config = Path("/etc/homelab-updates/inventory.json")
for path in (directory / "update_inventory.py", directory / "native_inventory.py", config):
    for entry in (path, *path.parents):
        info = entry.lstat()
        if info.st_uid or info.st_mode & 0o022 or stat.S_ISLNK(info.st_mode):
            raise ValueError("Untrusted host inventory installation")
sys.dont_write_bytecode = True
sys.path.insert(0, str(directory))
from update_inventory import collect
settings = json.loads(config.read_bytes())
# APT has its own worker observation and freshness window.
settings["apt"] = False
if any(settings.get(key) for key in ("executables", "openclawManifest", "nativeApplications", "dockerProjects")):
    print(json.dumps(collect(settings)))
else:
    print(json.dumps({"empty": True}))
`;

/** Reobserve non-APT software using the host's registered publisher and its own configuration.
 * @param target - Pinned SSH target belonging to this inventory source.
 * @param previous - Published report whose timestamp and APT coverage must be preserved.
 * @param signal - Worker cancellation and per-host deadline.
 * @returns Current local software, or the original report for a push-only publisher.
 */
export async function observeHostSoftware(
    target: UpdateTarget,
    previous: UpdateReport,
    signal: AbortSignal
): Promise<UpdateReport> {
    const result = await observeUpdateTarget(target, program, signal, {
        source: target.source,
    });
    if (result === null) return previous;
    const live = v.parse(
        v.union([v.strictObject({ empty: v.literal(true) }), updateReportSchema]),
        result
    );
    const os = previous.items.filter((item) => item.kind === "os");
    if ("empty" in live) return { ...previous, items: os };
    if (
        new Set(live.items.map((item) => item.id)).size !== live.items.length ||
        live.coveredKinds.includes("os") ||
        live.items.some((item) => !live.coveredKinds.includes(item.kind))
    ) {
        throw new Error("Invalid application inventory");
    }
    return {
        ...previous,
        complete: previous.complete && live.complete,
        coveredKinds: [
            ...previous.coveredKinds.filter((kind) => kind === "os"),
            ...live.coveredKinds,
        ],
        items: [...os, ...live.items],
    };
}
