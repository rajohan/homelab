import type { ToolContracts } from "./generated/tools";

export type InfrastructureInventory = NonNullable<
    ToolContracts["ops_infrastructure_inventory"]["unpagedOutput"]["inventory"]
>;
export type InfrastructureHost = InfrastructureInventory["hosts"][number];
export type FilesystemMetric = InfrastructureInventory["filesystems"][number];
export type ApplicationMetric = InfrastructureInventory["applications"][number];
export type ResourceState = InfrastructureHost["state"];
export type DiskHealthMetric = InfrastructureInventory["diskHealth"][number];
export type UpsMetric = InfrastructureInventory["power"][number];
export type PowerHistory =
    ToolContracts["ops_infrastructure_powerHistory"]["unpagedOutput"];
export type ServiceMetric = InfrastructureInventory["services"][number];
export type StoragePoolMetric = InfrastructureInventory["storage"][number];
export type ResourceAvailability =
    ToolContracts["ops_infrastructure_availability"]["unpagedOutput"];
export type AvailabilityKind =
    ToolContracts["ops_infrastructure_availability"]["input"]["kind"];
type AvailabilityCounts = ResourceAvailability["longHistory"]["month"][number];
export type InfrastructureHistory =
    ToolContracts["ops_infrastructure_history"]["unpagedOutput"];
export type HistoryRange = ToolContracts["ops_infrastructure_history"]["input"]["range"];
export { historyRanges } from "./generated/tools";

/** Add disjoint intervals of minute checks for the same resource.
 * @param intervals - Observed and healthy minute counts.
 * @returns Combined counts, including zero counts for empty input.
 */
export function sumAvailabilityCounts(
    intervals: readonly AvailabilityCounts[]
): AvailabilityCounts {
    let available = 0,
        observed = 0;
    for (const interval of intervals) {
        available += interval.available;
        observed += interval.observed;
    }
    return { available, observed };
}

/** Count scheduled minute checks in the interval, starting with the first tracked minute.
 * @param firstMinute - First tracked UTC minute since epoch, or null before tracking starts.
 * @param endMinute - Last included UTC minute since epoch.
 * @param duration - Number of minutes in the selected interval.
 * @returns Minutes that contribute to the uptime denominator.
 */
export function trackedAvailabilityMinutes(
    firstMinute: number | null,
    endMinute: number,
    duration: number
) {
    return firstMinute === null
        ? 0
        : Math.max(0, Math.min(duration, endMinute - firstMinute + 1));
}
