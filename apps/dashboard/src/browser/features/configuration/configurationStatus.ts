import type { HostConfiguration } from "./configurationQuery";

/**
 * Name what one host's stored report asks an operator to decide, in the order the Configuration section shows it.
 * @param report - One host's last report, when it has one.
 * @returns One status per kind of pending decision; empty when the report lists nothing or there is no report.
 */
export function configurationIssues(report: HostConfiguration["report"]): string[] {
    if (!report) return [];
    return [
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
 * @returns Hosts whose current report lists a decision, hosts whose last check failed and hosts never checked.
 */
export function configurationSummary(hosts: readonly HostConfiguration[]) {
    return {
        attention: hosts.filter(
            (host) => !host.error && configurationIssues(host.report).length > 0
        ),
        failed: hosts.filter((host) => host.error),
        unchecked: hosts.filter((host) => !host.error && !host.report),
    };
}
