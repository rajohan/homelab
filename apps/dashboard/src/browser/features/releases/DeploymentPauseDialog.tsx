import type { DeploymentPolicySummary } from "@homelab/contracts/deployment";

import { api } from "../../api/client";
import { PauseForm } from "../operations/PauseForm";

/**
 * Pause one deployment policy with a reason and optional explicit resumption time.
 * @param props - Versioned policy and dialog dismissal.
 * @returns Shared pause controls which leave already submitted deployments running.
 */
export function DeploymentPauseDialog({
    policy,
    label,
    changed,
    onClose,
}: {
    readonly policy: DeploymentPolicySummary;
    readonly label: string;
    readonly changed: boolean;
    readonly onClose: () => void;
}) {
    return (
        <PauseForm
            title="Pause deployment"
            description={`Automatic updates to ${label} will pause. A deployment already in progress will finish.`}
            submitLabel="Pause"
            reason={policy.reason}
            until={policy.until}
            warning={
                changed
                    ? "The deployment policy changed. Reopen it before pausing."
                    : undefined
            }
            onClose={onClose}
            onPause={(input, signal) =>
                api.releases.deployment.pause.mutate(
                    {
                        ...input,
                        target: policy.target,
                        version: policy.version,
                        paused: true,
                    },
                    { signal }
                )
            }
        />
    );
}
