import type { MonitoringRule } from "@homelab/contracts/alerts";

/**
 * Interpret a rule once for the status badge, inventory counts and filters.
 * @param rule Last evaluation reported by the monitoring service.
 * @param stale Whether the inventory is too old or unavailable.
 * @returns The observed state, accounting for the always-on Homelab heartbeat.
 */
export function monitoringState(rule: MonitoringRule, stale: boolean) {
    if (stale) return "unknown";
    if (rule.health === "error") return "error";
    if (rule.health !== "healthy" || rule.state === "unknown") return "unknown";
    if (rule.state === "pending") return "pending";
    if (rule.group === "homelab-alerting-heartbeat" && rule.name === "Watchdog")
        return rule.state === "firing" ? "heartbeat" : "missing";
    return rule.state;
}
