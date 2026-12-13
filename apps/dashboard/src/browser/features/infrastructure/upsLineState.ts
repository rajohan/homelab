import type { UpsMetric } from "@homelab/contracts/infrastructure";

/** Name where the UPS draws power from, without presenting a missing reading as mains power.
 * @param unit - One UPS from the latest inventory.
 * @returns The operator-facing line state.
 */
export function upsLineState(unit: UpsMetric): string {
    const status = [];
    if (unit.onBattery !== null) status.push(unit.onBattery ? "Battery" : "Mains");
    if (unit.lowBattery) status.push("Low battery");
    if (unit.forcedShutdown) status.push("Forced shutdown");
    return status.join(" · ") || "Not reported";
}
