import { ConfirmDialog, Notice } from "@homelab/ui";
import { useState } from "react";

import { api } from "../../api/client";
import { nonEmpty } from "../../api/nonEmpty";
import { useJobOperation } from "../jobs/useJobOperation";
import { RestartImpact } from "./RestartImpact";
import { restartGroups, restartLabel, type restartWorkload } from "./restartNavigation";

/** Confirm the exact observed services eligible for a fleet restart.
 * @param props - Selection frozen when the operator opened the dialog and its close handler.
 * @returns Service impacts grouped by host, plus any work left for individual action.
 */
export function RestartBatchDialog({
    workload,
    current,
    hiddenCount,
    onClose,
}: {
    readonly current: boolean;
    readonly hiddenCount: number;
    readonly workload: ReturnType<typeof restartWorkload>;
    readonly onClose: () => void;
}) {
    const [requestId] = useState(() => crypto.randomUUID());
    const groups = restartGroups(workload.eligible, "", "required", "dashboard");
    const operation = useJobOperation((_input: void, signal) =>
        api.maintenance.restartAll.mutate(
            {
                targets: nonEmpty(
                    workload.eligible.map(({ target, revision }) => ({
                        target,
                        revision,
                    }))
                ),
                requestId,
            },
            { signal }
        )
    );
    const total = workload.eligible.length;
    return (
        <ConfirmDialog
            title={`Restart ${total} ${total === 1 ? "service" : "services"}?`}
            description="Each service may be briefly unavailable. Independent hosts can progress together. Recovery is checked before the next restart on the same host."
            confirmDisabled={!current}
            confirmLabel={total === 1 ? "Restart service" : "Restart services"}
            onClose={onClose}
            onConfirm={async () => {
                await operation.mutateAsync();
                onClose();
            }}
        >
            <div className="space-y-3">
                {!current && (
                    <Notice tone="warning" urgent>
                        This batch changed or is unavailable. Close the dialog and review
                        the latest service list.
                    </Notice>
                )}
                {current && hiddenCount > 0 && (
                    <Notice tone="warning">
                        This includes {hiddenCount}{" "}
                        {hiddenCount === 1 ? "service" : "services"} hidden by your
                        filters.
                    </Notice>
                )}
                {groups.map(({ host, plans }) => (
                    <section
                        key={host.id}
                        aria-label={host.label}
                        className="rounded-lg border border-primary-700 bg-surface-card p-3"
                    >
                        <h3 className="mb-2 font-semibold wrap-anywhere text-primary-100">
                            {host.label}
                        </h3>
                        <ul className="divide-y divide-primary-700">
                            {plans.map((plan) => (
                                <li
                                    key={plan.target}
                                    className="min-w-0 py-2 text-sm first:pt-0 last:pb-0"
                                >
                                    <div className="font-medium wrap-anywhere text-primary-100">
                                        {restartLabel(plan)}
                                    </div>
                                    {plan.impact && (
                                        <p className="mt-1 leading-relaxed wrap-anywhere text-primary-400">
                                            {plan.impact}
                                        </p>
                                    )}
                                    {current && <RestartImpact plan={plan} readOnly />}
                                </li>
                            ))}
                        </ul>
                    </section>
                ))}
                {workload.external.length > 0 && (
                    <p className="text-sm text-primary-300">
                        {workload.external.length}{" "}
                        {workload.external.length === 1
                            ? "service needs"
                            : "services need"}{" "}
                        attention outside the dashboard.
                    </p>
                )}
                {workload.reboots.length > 0 && (
                    <p className="text-sm text-primary-300">
                        {workload.reboots.length}{" "}
                        {workload.reboots.length === 1
                            ? "host reboot requires"
                            : "host reboots require"}{" "}
                        a separate confirmation.
                    </p>
                )}
                {workload.unavailable.length > 0 && (
                    <p className="text-sm text-primary-300">
                        Currently unavailable for restart: {workload.unavailable.length}.
                    </p>
                )}
                {workload.awaiting.length > 0 && (
                    <p className="text-sm text-primary-300">
                        {workload.awaiting.length}{" "}
                        {workload.awaiting.length === 1 ? "service is" : "services are"}{" "}
                        awaiting a fresh check.
                    </p>
                )}
            </div>
        </ConfirmDialog>
    );
}
