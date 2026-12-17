import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { ConfirmDialog, Notice } from "@homelab/ui";
import { useState } from "react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";
import { ResourceImpact } from "./ResourceImpact";
import { type RestartPlan, restartTargetName } from "./restartNavigation";

/**
 * Confirm a specific observed restart with shared security verification and job activity.
 * @param props - Safe server-owned plan and modal lifecycle.
 * @returns An explicit service-impact confirmation, never an automatic restart.
 */
export function RestartDialog({
    plan,
    current,
    onClose,
}: {
    readonly plan: RestartPlan;
    readonly current: boolean;
    readonly onClose: () => void;
}) {
    const [requestId] = useState(() => crypto.randomUUID());
    const operation = useJobOperation(
        (input: ToolContracts["ops_maintenance_request"]["input"], signal) =>
            api.maintenance.request.mutate(input, { signal })
    );
    return (
        <ConfirmDialog
            title={`${plan.kind === "host" ? "Reboot" : "Restart"} ${restartTargetName(plan)}?`}
            confirmDisabled={!current}
            description={plan.impact}
            confirmLabel={plan.kind === "host" ? "Reboot host" : "Restart service"}
            variant="danger"
            onClose={onClose}
            onConfirm={async () => {
                await operation.mutateAsync({
                    target: plan.target,
                    revision: plan.revision,
                    requestId,
                });
                onClose();
            }}
        >
            {!current && (
                <Notice tone="warning" urgent>
                    This restart plan changed or is unavailable. Close the dialog and
                    review the latest check.
                </Notice>
            )}
            <p className="text-sm text-primary-300">
                {plan.kind === "host"
                    ? "The entire host will be unavailable until it boots again. Once the restart request is accepted, cancelling the job cannot undo it."
                    : "The selected service will be unavailable briefly. A stopped service will not be started by this action."}{" "}
                {plan.proxmox
                    ? "Active work drains first. Proxmox verifies the target and checks recovery independently."
                    : "The job verifies recovery before reporting success."}
            </p>
            {current && (
                <ResourceImpact
                    target={{ kind: "restart", id: plan.target, revision: plan.revision }}
                    readOnly
                />
            )}
        </ConfirmDialog>
    );
}
