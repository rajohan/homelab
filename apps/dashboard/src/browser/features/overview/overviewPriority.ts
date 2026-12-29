import { incidentTitle } from "../alerts/incidentTitle";
import {
    configurationIssues,
    configurationSummary,
} from "../configuration/configurationStatus";
import { restartWorkload } from "../maintenance/restartNavigation";
import { inventorySearch } from "../operations/inventoryLocation";
import { resourceLabel } from "../operations/resourceLabel";
import type { OverviewReadings } from "./useOverviewReadings";

export type Priority = {
    tone: "danger" | "warning" | "clear" | "unknown";
    title: string;
    detail: string;
    time?: string | undefined;
    to: "/alerts" | "/backups" | "/infrastructure" | "/jobs" | "/updates";
    hash?: string;
    search?:
        | { incident: string }
        | { backup: string }
        | { host: string }
        | { check: string }
        | { application: string };
    action: string;
};

/** Select a measured problem before incomplete coverage, and only report a clear result for observed domains.
 * @param r - Fresh observations and their independent availability.
 * @returns Current problems in priority order, or a single coverage summary when no problem is observed.
 */
export function overviewPriorities(r: OverviewReadings): Priority[] {
    const problems: Priority[] = [];
    const backup = r.protection.issue;
    const incident = r.alerts?.incidents.find((i) => i.state === "active");
    const urgent = incident?.severity === "error";
    if (r.active > 0)
        problems.push({
            tone: urgent ? "danger" : "warning",
            title: incident
                ? incidentTitle(incident.name)
                : `${r.active} active incidents`,
            detail: incident
                ? [
                      resourceLabel(incident.host),
                      resourceLabel(incident.service),
                      "Started",
                  ]
                      .filter(Boolean)
                      .join(" · ")
                : "Monitoring has reported a current problem.",
            time: incident?.startedAt,
            to: "/alerts",
            hash: "incidents",
            ...(incident ? { search: { incident: incident.id } } : {}),
            action: incident ? "Inspect incident" : "Inspect incidents",
        });
    if (backup) {
        const name =
            r.hosts.find((host) => host.host === backup.host)?.name || backup.host;
        const operation = backup.task === "pbs-verification" ? "verification" : "backup";
        const lastSuccess = backup.lastSuccessAt
            ? `Last successful ${operation}`
            : `No successful ${operation} reported`;
        problems.push({
            tone: backup.state === "failed" ? "danger" : "warning",
            title: `${resourceLabel(name)} ${operation} ${backup.state}`,
            detail:
                operation === "verification"
                    ? lastSuccess
                    : `${backup.task} · ${lastSuccess}`,
            time: backup.lastSuccessAt ?? undefined,
            to: "/backups",
            hash: "protection",
            search: { backup: backup.id },
            action: `Inspect ${operation}`,
        });
    }
    if (backup && !urgent && r.active > 0) problems.reverse();
    const failedHost = r.hosts.find((host) => host.state === "unhealthy");
    const failedProbe = r.probes.find((probe) => probe.state === "unhealthy");
    const failedApp = r.apps.find((app) => app.state === "unhealthy");
    if (failedHost)
        problems.push({
            tone: "danger",
            title: `${resourceLabel(failedHost.name)} needs attention`,
            detail: "Host monitoring reported an unhealthy state.",
            to: "/infrastructure",
            hash: "hosts",
            search: inventorySearch("hosts", failedHost.id),
            action: "Inspect host",
        });
    if (failedProbe)
        problems.push({
            tone: "danger",
            title: `${resourceLabel(failedProbe.name)} check failed`,
            detail: resourceLabel(failedProbe.host),
            to: "/infrastructure",
            hash: "services",
            search: inventorySearch("services", failedProbe.id),
            action: "Inspect service check",
        });
    if (failedApp)
        problems.push({
            tone: "danger",
            title: `${resourceLabel(failedApp.name)} needs attention`,
            detail: resourceLabel(failedApp.host),
            to: "/infrastructure",
            hash: "applications",
            search: inventorySearch("applications", failedApp.id),
            action: "Inspect application",
        });
    if (r.queue && (r.queue.control.paused || !r.queue.workers.some((w) => w.online)))
        problems.push({
            tone: "warning",
            title: r.queue.control.paused
                ? "Background work is paused"
                : "No worker is online",
            detail: `${r.jobCount("queued")} queued · ${r.jobCount("running")} running`,
            to: "/jobs",
            hash: "workers",
            action: "Inspect jobs",
        });
    if (r.security > 0)
        problems.push({
            tone: "warning",
            title: `${r.security} security ${r.security === 1 ? "update" : "updates"} available`,
            detail: r.incompleteSources
                ? `${r.incompleteSources} ${r.incompleteSources === 1 ? "source has" : "sources have"} incomplete checks.`
                : `${r.reports.length} ${r.reports.length === 1 ? "source" : "sources"} checked.`,
            to: "/updates",
            hash: "software",
            action: "Inspect updates",
        });
    const hostNames = new Map<string, string>();
    for (const source of r.sources ?? []) {
        if (source.restart?.required && !source.restart.stale)
            hostNames.set(source.id.toLowerCase(), source.label);
    }
    const plans = r.restartPlans ?? [];
    const work = restartWorkload(plans);
    for (const plan of work.reboots)
        hostNames.set(plan.source.toLowerCase(), plan.host.label);
    const services = [...work.dashboard, ...work.external];
    if (hostNames.size > 0 || services.length > 0) {
        const affectedHosts = [
            ...new Set([
                ...hostNames.values(),
                ...services.map((plan) => plan.host.label),
            ]),
        ].toSorted();
        const counts = [];
        if (hostNames.size > 0)
            counts.push(`${hostNames.size} ${hostNames.size === 1 ? "host" : "hosts"}`);
        if (services.length > 0)
            counts.push(
                `${services.length} ${services.length === 1 ? "service" : "services"}`
            );
        const names = new Intl.ListFormat("en", {
            style: "long",
            type: "conjunction",
        }).format(affectedHosts.map((host) => resourceLabel(host)));
        problems.push({
            tone: "warning",
            title: [...services, ...work.reboots].some((plan) => plan.required === null)
                ? `${counts.join(" and ")} reported for restart`
                : `${counts.join(" and ")} ${hostNames.size + services.length === 1 ? "needs" : "need"} a restart`,
            detail: [
                names,
                work.eligible.length > 0 && `${work.eligible.length} in dashboard`,
                work.awaiting.length > 0 &&
                    `${work.awaiting.length} awaiting a fresh check`,
                work.external.length > 0 && `${work.external.length} outside dashboard`,
                work.incompleteHosts.length > 0 &&
                    `Incomplete checks on ${work.incompleteHosts.map((host) => resourceLabel(host)).join(", ")}`,
            ]
                .filter(Boolean)
                .join(" · "),
            to: "/updates",
            hash: "maintenance",
            action: "Review restarts",
        });
    }
    const configuration = configurationSummary(r.hostConfiguration ?? []);
    const unverified = [
        configuration.failed.length > 0 &&
            `Check failed on ${configuration.failed.map((host) => resourceLabel(host.label)).join(", ")}`,
        configuration.stale.length > 0 &&
            `Check expired on ${configuration.stale.map((host) => resourceLabel(host.label)).join(", ")}`,
        configuration.unchecked.length > 0 &&
            `Not checked on ${configuration.unchecked.map((host) => resourceLabel(host.label)).join(", ")}`,
    ].filter(Boolean);
    if (configuration.attention.length > 0)
        problems.push({
            tone: "warning",
            title: `Config issue on ${configuration.attention.length} ${configuration.attention.length === 1 ? "host" : "hosts"}`,
            detail: [
                ...configuration.attention.map(
                    (host) =>
                        `${resourceLabel(host.label)}: ${configurationIssues(host).join(", ")}`
                ),
                ...unverified,
            ].join(" · "),
            to: "/updates",
            hash: "configuration",
            action: "Review configuration",
        });
    if (problems.length > 0)
        return problems.toSorted(
            (a, b) => Number(b.tone === "danger") - Number(a.tone === "danger")
        );
    if (r.pending)
        return [
            {
                tone: "unknown",
                title: "Checking status",
                detail: "Waiting for current observations.",
                to: "/infrastructure",
                hash: "hosts",
                action: "View infrastructure",
            },
        ];
    // Incomplete or unavailable observations can hide a problem, so they ask for attention
    // as a warning.
    const missing = [
        { hash: "hosts", rows: r.hosts },
        { hash: "applications", rows: r.apps },
        { hash: "services", rows: r.probes },
    ].find((group) => group.rows.some((row) => row.state === "unknown"));
    if (!r.inventory || r.hosts.length === 0 || missing)
        return [
            {
                tone: "warning",
                title: "Infrastructure visibility is incomplete",
                detail: "Some resources have no current health reading.",
                to: "/infrastructure",
                hash: missing?.hash ?? "hosts",
                action: "Inspect infrastructure",
            },
        ];
    if (!r.alerts)
        return [
            {
                tone: "warning",
                title: "Incident status is unavailable",
                detail: "Current monitoring coverage could not be confirmed.",
                to: "/alerts",
                hash: "incidents",
                action: "Inspect monitoring",
            },
        ];
    if (r.protection.rows.length === 0 || r.protection.counts.unknown > 0)
        return [
            {
                tone: "warning",
                title: "Backup coverage is incomplete",
                detail: "Current protection could not be confirmed for all backup tasks.",
                to: "/backups",
                hash: "protection",
                action: "Inspect backups",
            },
        ];
    if (r.reports.length === 0 || r.incompleteSources)
        return [
            {
                tone: "warning",
                title: "Update inventory is incomplete",
                detail:
                    r.unknown > 0
                        ? `${r.unknown} ${r.unknown === 1 ? "package has" : "packages have"} no confirmed update status.`
                        : "One or more software sources have no current report.",
                to: "/updates",
                hash: "software",
                action: "Inspect updates",
            },
        ];
    if (!r.dependencies.fresh || r.dependencies.unknown > 0)
        return [
            {
                tone: "warning",
                title: "Source dependency checks are incomplete",
                detail: r.dependencies.unknown
                    ? `No current version for ${r.dependencies.unknown} of ${r.dependencies.items.length} dependencies.`
                    : "No current report for this release.",
                to: "/updates",
                hash: "dependencies",
                action: "Inspect dependencies",
            },
        ];
    if (
        !r.restartPlans?.length ||
        work.incompleteHosts.length > 0 ||
        r.sources?.some(
            (source) =>
                source.restart &&
                (source.restart.stale || source.restart.required === null)
        )
    )
        return [
            {
                tone: "warning",
                title: "Restart status is incomplete",
                detail:
                    work.incompleteHosts.length > 0
                        ? `Incomplete checks on ${work.incompleteHosts.map((host) => resourceLabel(host)).join(", ")}.`
                        : "Some hosts or services have no current restart observation.",
                to: "/updates",
                hash: "maintenance",
                action: "Review restarts",
            },
        ];
    if (!r.hostConfiguration?.length || unverified.length > 0)
        return [
            {
                tone: "warning",
                title: "Configuration status is incomplete",
                detail:
                    unverified.length > 0
                        ? `${unverified.join(" · ")}.`
                        : "No current host configuration reports are available.",
                to: "/updates",
                hash: "configuration",
                action: "Review configuration",
            },
        ];
    if (!r.queue)
        return [
            {
                tone: "warning",
                title: "Worker status is unavailable",
                detail: "Current queue activity could not be confirmed.",
                to: "/jobs",
                hash: "workers",
                action: "Inspect jobs",
            },
        ];
    return [
        {
            tone: "clear",
            title: "No active problems reported",
            detail: "No active incidents. Backup, update, restart, configuration and worker observations are current.",
            to: "/infrastructure",
            hash: "hosts",
            action: "View infrastructure",
        },
    ];
}
