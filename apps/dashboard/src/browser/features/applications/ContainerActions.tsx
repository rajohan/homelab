import type { ManagedApplication } from "@homelab/contracts/applications";

import { resourceLabel } from "../operations/resourceLabel";
import { ApplicationActions } from "./ApplicationActions";

/** Keep each container action tied to the worker's exact target, revision and affected neighbours.
 * @returns The existing confirmed lifecycle actions for this container.
 */
export function ContainerActions({
    container,
    available,
}: {
    readonly container: ManagedApplication;
    readonly available: boolean;
}) {
    return (
        <ApplicationActions
            host={container.host}
            selection={{ kind: "container", target: container.containerId }}
            revision={container.actionRevision ?? container.revision}
            relatedApplications={container.relatedApplications ?? []}
            name={
                (container.containerName || container.name) +
                " on " +
                resourceLabel(container.host)
            }
            states={[container.state]}
            disabled={!available}
        />
    );
}
