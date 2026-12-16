import type { UpsMetric } from "@homelab/contracts/infrastructure";

/** Name where the UPS draws power from, without presenting a missing reading as mains power.
 * @param unit - One UPS from the latest inventory.
 * @returns The operator-facing line state.
 */
export function upsLineState(unit: UpsMetric): string {
    const status = [];
    if (unit.onBattery && !unit.lowBattery) status.push("On battery");
    if (unit.onBattery === false) status.push("Mains");
    if (unit.lowBattery) status.push("Low battery");
    if (unit.forcedShutdown) status.push("Forced shutdown");
    return status.join(" · ") || "Not reported";
}
