import type { BackupGroup, BackupState, BackupTask } from "@homelab/contracts/backups";
import type { InfrastructureHost } from "@homelab/contracts/infrastructure";
import {
    Archive,
    Boxes,
    Container,
    DatabaseBackup,
    Monitor,
    Server,
    ShieldCheck,
} from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";

const tasks = {
    "db-selected-logical": ["Database dumps", DatabaseBackup],
    "pve-host": ["PVE recovery", Server],
    "sentinel-host": ["Sentinel recovery", Server],
    "pbs-config": ["PBS configuration", Archive],
    "pve-guest-job": ["Guest backups", Boxes],
    "pbs-verification": ["Datastore verification", ShieldCheck],
} as const;

const priorities = {
    failed: 0,
    overdue: 1,
    disabled: 2,
    unknown: 3,
    running: 4,
    healthy: 5,
};

export type BackupFilter =
    | "tasks"
    | "snapshots"
    | "healthy"
    | "running"
    | "attention"
    | "unknown"
    | "verified"
    | "unverified"
    | "failed"
    | "protected";

function identify(group: BackupGroup, names: Map<string, string>) {
    const [kind, id, extra] = group.name.split("/");
    const location = [group.datastore, group.namespace].filter(Boolean).join(" · ");
    if (!id || extra !== undefined || (kind !== "host" && kind !== "vm" && kind !== "ct"))
        return { title: group.name, detail: location, icon: Archive };
    if (kind === "host")
        return { title: resourceLabel(id), detail: "Host · " + location, icon: Server };
    const name = group.summary?.taskId && names.get(group.name);
    const guest = (kind === "vm" ? "VM " : "Container ") + id;
    return {
        title: name || guest,
        detail: name ? guest + " · " + location : location,
        icon: kind === "vm" ? Monitor : Container,
    };
}

function guestNames(hosts: readonly InfrastructureHost[]) {
    const names = new Map<string, string>();
    for (const host of hosts) {
        if (!host.guestId || (host.kind !== "vm" && host.kind !== "container")) continue;
        const id = host.guestId.replace(/^(qemu|lxc)\//, "");
        const key = (host.kind === "vm" ? "vm/" : "ct/") + id;
        // A reused ID across clusters is not an unambiguous guest label.
        names.set(key, names.has(key) ? "" : resourceLabel(host.name));
    }
    return names;
}

function counts(group: BackupGroup, stale: boolean) {
    if (stale || !group.summary) return;
    const { verified, failed, protected: locked } = group.summary;
    return {
        verified,
        failed,
        protected: locked,
        unverified: group.snapshotCount - verified - failed,
    };
}

function taskName(task: BackupTask) {
    // This is a display fallback when the catalog is absent. Joining always uses IDs.
    const parts = task.host === "pbs" && /^pbs-(vm|ct|host)-(.+)$/.exec(task.task);
    if (parts) {
        const [, kind, id] = parts;
        if (kind === "host")
            return { title: resourceLabel(id), icon: Server, detail: "PBS · Host" };
        return {
            title: (kind === "vm" ? "VM " : "Container ") + id,
            icon: kind === "vm" ? Monitor : Container,
            detail: "PBS",
        };
    }
    const [title, icon] = Object.hasOwn(tasks, task.task)
        ? tasks[task.task as keyof typeof tasks]
        : ([resourceLabel(task.task.replaceAll("-", " ")), Archive] as const);
    return { title, icon, detail: resourceLabel(task.host) };
}

function status(task: BackupTask | undefined, stale: boolean): BackupState | undefined {
    if (!task) return undefined;
    return stale ? "unknown" : task.state;
}

/** Join only exact worker IDs from the server. Either stream can arrive or fail independently.
 * @param jobs - Task observations with their own availability boundary.
 * @param catalog - PBS groups and catalog freshness.
 * @param hosts - Current guest labels for the known local PBS groups.
 * @returns A row per group and unmatched task, and independent totals for snapshots.
 */
export function backupTargets(
    jobs: { rows: readonly BackupTask[]; stale: boolean },
    catalog: { groups: readonly BackupGroup[]; stale: boolean },
    hosts: readonly InfrastructureHost[]
) {
    const names = guestNames(hosts);
    const remaining = new Map(jobs.rows.map((task) => [task.id, task]));
    const totals = { snapshots: 0, verified: 0, unverified: 0, failed: 0, protected: 0 };
    let complete = !catalog.stale;
    const rows = catalog.groups.map((group) => {
        const id = group.summary?.taskId;
        const task = id ? remaining.get(id) : undefined;
        if (id) remaining.delete(id);
        const summary = counts(group, catalog.stale);
        totals.snapshots += group.snapshotCount;
        if (summary) {
            totals.verified += summary.verified;
            totals.unverified += summary.unverified;
            totals.failed += summary.failed;
            totals.protected += summary.protected;
        } else complete = false;
        return {
            key: id ?? group.id,
            ...identify(group, names),
            task,
            group,
            summary,
            state: status(task, jobs.stale),
        };
    });
    const targets = [
        ...rows,
        ...Array.from(remaining.values(), (task) => ({
            key: task.id,
            ...taskName(task),
            task,
            group: undefined,
            summary: undefined,
            state: status(task, jobs.stale),
        })),
    ].toSorted(
        (a, b) =>
            a.title.localeCompare(b.title, undefined, { numeric: true }) ||
            a.key.localeCompare(b.key)
    );
    return { targets, totals, complete };
}

export type BackupTarget = ReturnType<typeof backupTargets>["targets"][number];

/** Rank a failed snapshot ahead of a successful job for the same group.
 * @param row - Joined task and catalog observations.
 * @returns A lower value for a more urgent issue.
 */
export function backupPriority(row: BackupTarget) {
    if (row.summary?.failed) return 0;
    return row.state ? priorities[row.state] : priorities.unknown;
}

/** Match the selected counter against its own source, and search the actual identifiers too.
 * @param row - One joined target.
 * @param filter - Optional metric selected in the overview.
 * @param search - Lowercase search text with surrounding whitespace removed.
 * @returns Whether this item belongs in the current list.
 */
export function matchesBackup(
    row: BackupTarget,
    filter: BackupFilter | undefined,
    search: string
) {
    const { task, group, state, summary } = row;
    if (
        search &&
        ![
            row.title,
            row.detail,
            task?.host,
            task?.task,
            group?.name,
            group?.datastore,
            group?.namespace,
        ].some((value) => value?.toLowerCase().includes(search))
    )
        return false;
    switch (filter) {
        case undefined: {
            return true;
        }
        case "tasks": {
            return Boolean(task);
        }
        case "snapshots": {
            return Boolean(group);
        }
        case "attention": {
            return state === "overdue" || state === "failed" || state === "disabled";
        }
        case "verified":
        case "failed":
        case "unverified":
        case "protected": {
            return Boolean(summary?.[filter]);
        }
        default: {
            return state === filter;
        }
    }
}
