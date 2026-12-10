import type { UpdateItem } from "@homelab/contracts/updates";
import { Badge } from "@homelab/ui";

/**
 * Render update availability independently of installation permission or pin policy.
 * @returns Security, held, available, waiting-for-rollout, current or unknown status.
 */
export function UpdateStatus({
    item,
    stale,
    manualReview,
}: {
    readonly item: UpdateItem;
    readonly stale: boolean;
    readonly manualReview?: boolean;
}) {
    if (stale) return <Badge tone="warning">Stale check</Badge>;
    if (item.held)
        return (
            <Badge tone={item.status === "available" ? "warning" : "neutral"}>
                {item.status === "available" ? "Held update" : "Held"}
            </Badge>
        );
    if (item.status === "available")
        return (
            <Badge tone={item.security ? "danger" : "warning"}>
                {item.security && "Security update"}
                {item.security && manualReview && " · "}
                {manualReview && "Manual review required"}
                {!item.security && !manualReview && "Update available"}
            </Badge>
        );
    if (item.rollout)
        return (
            <Badge
                tone="info"
                title={`${item.name}'s update server does not offer ${item.rollout} to this server yet.`}
            >
                {`Waiting for ${item.name}'s rollout`}
            </Badge>
        );
    return (
        <Badge tone={item.status === "current" ? "positive" : "neutral"}>
            {item.status === "current" ? "Current" : "Not checked"}
        </Badge>
    );
}
