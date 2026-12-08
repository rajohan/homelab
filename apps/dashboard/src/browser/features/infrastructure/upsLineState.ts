import type { UpsMetric } from "@homelab/contracts/infrastructure";

/** Name where the UPS draws power from, without presenting a missing reading as mains power.
 * @param unit - One UPS from the latest inventory.
 * @returns The operator-facing line state.
 */
export function upsLineState(unit: UpsMetric): string {
    if (unit.onBattery === null) return "Not reported";
    const source = unit.onBattery ? "Battery" : "Mains";
    if (unit.forcedShutdown) return `${source}, forced shutdown`;
    return unit.onBattery && unit.lowBattery ? "Battery, low" : source;
}
