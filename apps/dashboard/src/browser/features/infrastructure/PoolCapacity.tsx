import type { StoragePoolMetric } from "@homelab/contracts/infrastructure";
import { formatMetric, utilization } from "@homelab/ui";

/**
 * Show a single reported limit without aggregating potentially overlapping pools.
 * @param props - One pool and the freshness of the inventory that supplied it.
 * @returns Used and remaining capacity, or only the observations available.
 */
export function PoolCapacity({
    pool,
    stale,
}: {
    readonly pool: StoragePoolMetric;
    readonly stale: boolean;
}) {
    const used = stale ? null : pool.used;
    const size = stale ? null : pool.size;
    const percent = utilization(used, size);
    const remaining = size !== null && used !== null && size > 0 ? size - used : null;
    const high = percent !== null && percent >= 90;
    return (
        <span className="grid min-w-0 gap-2 text-xs tabular-nums">
            <span className="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-1">
                <span className="inline-flex items-baseline gap-1 text-primary-400">
                    <strong
                        className={`text-xl font-semibold tracking-tight ${high ? "text-amber-300" : "text-primary-50"}`}
                    >
                        {percent === null ? "—" : formatMetric(percent, "percent")}
                    </strong>
                    used
                </span>
                {remaining !== null && (
                    <span className={high ? "text-amber-300" : "text-primary-300"}>
                        {formatMetric(Math.abs(remaining), "bytes")}{" "}
                        {remaining < 0 ? "over limit" : "left"}
                    </span>
                )}
            </span>
            <span
                className={`resource-track pool-track ${high ? "text-amber-300" : "text-teal-300"}`}
                aria-hidden="true"
            >
                {percent !== null && (
                    <span style={{ width: Math.min(100, Math.max(0, percent)) + "%" }} />
                )}
            </span>
            <span className="text-primary-400">
                {used === null && size === null ? (
                    "Capacity not reported"
                ) : (
                    <>
                        {used !== null && (
                            <span className="text-primary-200">
                                {formatMetric(used, "bytes")}
                            </span>
                        )}
                        {size === null ? (
                            " used"
                        ) : (
                            <span>
                                {" "}
                                {used !== null && "of "}
                                {formatMetric(size, "bytes")}
                                {used === null && " total"}
                            </span>
                        )}
                    </>
                )}
            </span>
        </span>
    );
}
