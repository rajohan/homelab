import type { UpsMetric } from "@homelab/contracts/infrastructure";
import { EmptyState } from "@homelab/ui";

import { PowerUnit } from "./PowerUnit";

/**
 * Show each UPS with its line state, battery and load, and the limits it reports itself.
 * @returns The monitored UPS units with current readings and history; a stale inventory shows neither state nor readings as current.
 */
export function PowerInventory({
    units,
    stale,
}: {
    readonly units: readonly UpsMetric[];
    readonly stale: boolean;
}) {
    if (units.length === 0) return <EmptyState message="No UPS reported." />;
    return (
        <div className="space-y-4">
            {units.map((row) => (
                <PowerUnit key={row.id} row={row} stale={stale} />
            ))}
        </div>
    );
}
