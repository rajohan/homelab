import type { ApplicationMetric } from "@homelab/contracts/infrastructure";

import { applicationDirectory } from "../applications/applicationDirectory";
import { ApplicationInspector } from "../applications/ApplicationInspector";
import { useApplicationControl } from "../applications/useApplicationControl";

/** Open the same inspector from a host or Overview, including controls for a unique managed match.
 * @returns Monitoring history and all available container details for the selected service.
 */
export function ApplicationDetails({
    application,
    applications,
    capturedAt,
    cores,
    stale = false,
    onClose,
}: {
    readonly application: ApplicationMetric;
    readonly applications: readonly ApplicationMetric[];
    readonly capturedAt: string | undefined;
    readonly cores: number | null;
    readonly stale?: boolean;
    readonly onClose: () => void;
}) {
    const control = useApplicationControl();
    const entry = applicationDirectory(applications, control.containers).find(
        (row) => row.metric?.id === application.id
    );
    return (
        <ApplicationInspector
            entry={
                entry ?? {
                    id: "metric:" + application.id,
                    name: application.name,
                    host: application.host,
                    project: application.project,
                }
            }
            capturedAt={capturedAt}
            cores={cores}
            stale={stale}
            available={control.available(application.host)}
            logsAvailable={control.logsAvailable(application.host)}
            onClose={onClose}
        />
    );
}
