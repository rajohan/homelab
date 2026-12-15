import { Badge } from "@homelab/ui";

/**
 * Share collection freshness presentation without mistaking it for resource health.
 * @returns A compact badge for unconfigured, missing or stale observations.
 */
export function ObservationBadge({
    configured,
    unconfiguredLabel = "Not configured",
    available,
    stale,
}: {
    readonly unconfiguredLabel?: string;
    readonly configured: boolean;
    readonly available: boolean;
    readonly stale: boolean;
}) {
    if (!configured) return <Badge tone="neutral">{unconfiguredLabel}</Badge>;
    if (!available) return <Badge tone="warning">Awaiting data</Badge>;
    if (stale)
        return (
            <Badge tone="warning">
                Stale<span className="sr-only"> data</span>
            </Badge>
        );
    return null;
}
