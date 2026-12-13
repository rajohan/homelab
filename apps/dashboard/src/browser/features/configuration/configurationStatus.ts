import type { HostConfiguration } from "./configurationQuery";

/**
 * Name what one host's stored report asks an operator to decide, in the order the Configuration section shows it.
 * @param host - One host's last report, when it has one.
 * @returns One status per kind of pending decision; empty when the report lists nothing or there is no report.
 */
export function configurationIssues(host: HostConfiguration): string[] {
    const { report, desiredVersion } = host;
    if (!report) return [];
    return [
        (!report.catalog || !report.toolVersion || report.applyPending === null) &&
            "Host tool unverified",
        report.applyPending === true && "Apply pending",
        report.toolVersion && report.toolVersion !== desiredVersion
            ? "Release differs"
            : Boolean(report.catalog && host.catalogMatch !== true) &&
              (host.catalogMatch === false
                  ? "File catalog differs"
                  : "File catalog unverified"),
        [report.changed, report.removed, report.notEnabled].some(
            (list) => list.length > 0
        ) && "Configuration outdated",
        report.missing.length > 0 && "Configuration missing",
        report.guarded.length > 0 && "Manual approval required",
        report.restartRequired.length > 0 && "Service restart required",
        report.retiredAccounts.length > 0 && "Retired account",
    ].filter((issue) => issue !== false);
}

/**
 * Sort hosts by what their last configuration check says, as the Configuration section and Overview count them.
 * @param hosts - Every checked host's stored configuration report.
 * @returns Current reports split by pending work, plus expired, failed and missing checks.
 */
export function configurationSummary(hosts: readonly HostConfiguration[]) {
    const groups: Record<
        "clear" | "attention" | "stale" | "failed" | "unchecked",
        HostConfiguration[]
    > = {
        clear: [],
        attention: [],
        stale: [],
        failed: [],
        unchecked: [],
    };
    for (const host of hosts) {
        if (host.error !== null) groups.failed.push(host);
        else if (!host.report) groups.unchecked.push(host);
        else if (!host.current) groups.stale.push(host);
        else if (configurationIssues(host).length > 0) groups.attention.push(host);
        else groups.clear.push(host);
    }
    return groups;
}
