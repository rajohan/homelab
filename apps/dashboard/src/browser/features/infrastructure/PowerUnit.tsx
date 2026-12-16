import type { UpsMetric } from "@homelab/contracts/infrastructure";
import { Badge, SectionPanel } from "@homelab/ui";
import { BatteryWarning, Zap } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { PowerFlow } from "./PowerFlow";
import { PowerHistory } from "./PowerHistory";
import { ResourceStatus } from "./ResourceStatus";
import { upsLineState } from "./upsLineState";

/**
 * Keep UPS supply, load, runtime and their histories together.
 * @param props - One UPS and the age status of the inventory.
 * @returns Measured power flow with the last known limits and independent historical readings.
 */
export function PowerUnit({
    row,
    stale,
}: {
    readonly row: UpsMetric;
    readonly stale: boolean;
}) {
    const critical = !stale && (row.forcedShutdown || row.lowBattery);
    const sourceTone = row.onBattery ? "warning" : "neutral";
    const tone = critical ? "danger" : sourceTone;
    return (
        <SectionPanel
            title={`UPS · ${resourceLabel(row.host)}`}
            icon={critical ? BatteryWarning : Zap}
            badge={
                <span className="flex min-w-0 flex-wrap items-center gap-2">
                    {(stale ||
                        row.state !== "unhealthy" ||
                        (!row.onBattery && !critical)) && (
                        <ResourceStatus state={stale ? "unknown" : row.state} />
                    )}
                    {!stale && (row.onBattery !== null || critical) && (
                        <Badge tone={tone}>{upsLineState(row)}</Badge>
                    )}
                </span>
            }
            {...(stale || row.onBattery === null
                ? { description: "Power source not reported" }
                : {})}
        >
            <PowerFlow row={row} stale={stale} />
            <PowerHistory unit={row} />
        </SectionPanel>
    );
}
