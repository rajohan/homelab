import { ResourceStatus } from "../infrastructure/ResourceStatus";
import { type ApplicationEntry, containerNeedsAttention } from "./applicationDirectory";
import { ApplicationStatus } from "./ApplicationStatus";

/**
 * Highlight an observed container failure even if the last monitoring check passed.
 * @param props - One directory entry and the independent freshness of both observations.
 * @returns The same primary health indicator in the inventory and its inspector.
 */
export function ApplicationHealth({
    entry,
    stale,
    available,
}: {
    readonly entry: ApplicationEntry;
    readonly stale: boolean;
    readonly available: boolean;
}) {
    const { metric, container } = entry;
    if (container && (!metric || containerNeedsAttention(container, available)))
        return (
            <ApplicationStatus
                state={container.state}
                health={container.health}
                available={available}
            />
        );
    return <ResourceStatus state={stale || !metric ? "unknown" : metric.state} />;
}
