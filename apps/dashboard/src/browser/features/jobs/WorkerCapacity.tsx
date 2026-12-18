import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { OpenArrow } from "@homelab/ui";
import { Cpu } from "lucide-react";
import { useId } from "react";

import { Elapsed } from "../mira/Elapsed";

type Workers = ToolContracts["ops_worker_overview"]["unpagedOutput"]["workers"];

/** Show the occupancy of reporting processes without promising that a given job is eligible.
 * @param props - Recent processes, collection freshness and a link to the complete breakdown.
 * @returns Capacity on online workers only. Reservations are a policy, not another busy slot.
 */
export function WorkerCapacity({
    workers,
    oldest,
    stale,
    onOpen,
}: {
    readonly workers: Workers;
    readonly oldest: string | null;
    readonly stale: boolean;
    readonly onOpen: () => void;
}) {
    const label = useId();
    const online = workers.filter((worker) => worker.online);
    const capacity = online.reduce((n, w) => n + w.capacity, 0);
    const busy = online.reduce((n, w) => n + w.active, 0);
    const reserved = online.reduce((n, w) => n + w.reservedCapacity, 0);
    return (
        <button
            className="worker-capacity"
            type="button"
            aria-label="Worker details"
            aria-describedby={label}
            onClick={onOpen}
        >
            <span id={label} className="@container/capacity grid min-w-0 gap-2.5">
                <span className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
                    <span className="inline-flex items-center gap-1.5 font-medium text-primary-100">
                        <Cpu size={15} aria-hidden="true" />
                        {stale ? "Worker details" : online.length + " online"}
                    </span>
                    {!stale && capacity > 0 && (
                        <span>
                            {busy} / {capacity} in use
                        </span>
                    )}
                </span>
                {!stale && capacity > 0 && (
                    <span aria-hidden="true" className="worker-meter">
                        {Array.from({ length: Math.min(capacity, 32) }, (_, index) => {
                            const fill = Math.max(
                                0,
                                Math.min(
                                    1,
                                    (busy * Math.min(capacity, 32)) / capacity - index
                                )
                            );
                            return (
                                <span key={index}>
                                    <span style={{ width: fill * 100 + "%" }} />
                                </span>
                            );
                        })}
                    </span>
                )}
                {!stale && (reserved > 0 || oldest) && (
                    <span className="flex flex-col gap-x-3 gap-y-1 text-primary-400 tabular-nums @min-[21rem]/capacity:flex-row @min-[21rem]/capacity:items-center @min-[21rem]/capacity:justify-between">
                        {reserved > 0 && <span>{reserved} reserved for short jobs</span>}
                        {oldest && (
                            <span>
                                Oldest wait{" "}
                                <Elapsed since={oldest} label="Queued since" />
                            </span>
                        )}
                    </span>
                )}
                {!stale && online.length === 0 && <span>No online capacity</span>}
            </span>
            <OpenArrow />
        </button>
    );
}
