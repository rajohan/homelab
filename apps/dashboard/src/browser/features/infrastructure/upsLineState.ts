import type { UpsMetric } from "@homelab/contracts/infrastructure";

/** Name where the UPS draws power from, without presenting a missing reading as mains power.
 * @param unit - One UPS from the latest inventory.
 * @returns The operator-facing line state.
 */
export function upsLineState(unit: UpsMetric): string {
    if (unit.onBattery === null) return "Not reported";
    if (!unit.onBattery) return "Mains";
    return unit.lowBattery ? "Battery, low" : "Battery";
}
