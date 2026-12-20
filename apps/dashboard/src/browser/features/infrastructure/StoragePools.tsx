import type { StoragePoolMetric } from "@homelab/contracts/infrastructure";
import { DetailSection, EmptyState, OpenArrow } from "@homelab/ui";
import { Database } from "lucide-react";

import { resourceLabel, storageTypeLabel } from "../operations/resourceLabel";
import { PoolCapacity } from "./PoolCapacity";
import { ResourceStatus } from "./ResourceStatus";

/**
 * Reuse the same independent pool capacities in Storage and in a host inspector.
 * @param props - Ordered pools and either a host anchor or an inventory selection handler.
 * @returns One card per pool, linked to availability in the storage inventory.
 */
export function StoragePools({
    stale,
    pools,
    anchor,
    onSelect,
}: {
    readonly stale: boolean;
    readonly pools: readonly StoragePoolMetric[];
} & (
    | { readonly anchor: string; readonly onSelect?: never }
    | { readonly anchor?: never; readonly onSelect: (id: string) => void }
)) {
    const cards = (
        <ul
            aria-label="Storage pool capacity"
            className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,18rem),1fr))] gap-3"
        >
            {pools.map((pool) => {
                const content = (
                    <>
                        <span className="resource-heading">
                            <Database size={18} aria-hidden="true" />
                            <span className="min-w-0">
                                <span
                                    title={pool.name}
                                    className={`text-sm leading-6 font-medium wrap-anywhere ${onSelect ? "line-clamp-2" : "block"}`}
                                >
                                    {resourceLabel(pool.name)}
                                </span>
                                <span className="block text-xs wrap-anywhere text-primary-400">
                                    {resourceLabel(pool.node)} ·{" "}
                                    {storageTypeLabel(pool.type)}
                                </span>
                            </span>
                            <ResourceStatus state={stale ? "unknown" : pool.state} />
                            {onSelect && <OpenArrow className="text-primary-400" />}
                        </span>
                        <span className="mt-auto block pt-3">
                            <PoolCapacity pool={pool} stale={stale} />
                        </span>
                    </>
                );
                return (
                    <li key={pool.id} className="min-w-0">
                        {onSelect ? (
                            <button
                                type="button"
                                className="resource-card @container/dial"
                                id={"inspect-storage-pool:" + pool.id}
                                onClick={() => onSelect("pool:" + pool.id)}
                            >
                                {content}
                            </button>
                        ) : (
                            <div className="resource-card @container/dial">{content}</div>
                        )}
                    </li>
                );
            })}
        </ul>
    );
    if (onSelect) return cards;
    return (
        <DetailSection title="Storage pools" anchor={anchor} icon={Database}>
            {pools.length > 0 ? (
                cards
            ) : (
                <EmptyState message="No storage pools reported." />
            )}
        </DetailSection>
    );
}
