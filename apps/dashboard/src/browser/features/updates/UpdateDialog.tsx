import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { UpdateItem } from "@homelab/contracts/updates";
import { ConfirmDialog, ErrorNotice, LoadingState, Notice } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";
import { prepareUpdate } from "./prepareUpdate";
import { updateVersion } from "./updateVersion";

function installationDescription(item: UpdateItem): string {
    if (item.id === "ha:os")
        return "The Home Assistant VM will restart to activate the new OS. The dashboard will verify its boot slot, Supervisor and Core.";
    if (item.id.startsWith("ha:"))
        return "Home Assistant services may be interrupted while Supervisor installs this version.";
    return (
        ordinaryInstallationDescription(item.kind) +
        " Services may be interrupted. The host will not restart automatically."
    );
}

function ordinaryInstallationDescription(kind: UpdateItem["kind"]): string {
    if (kind === "runtime")
        return "The shared runtime and its default entrypoints will change. Existing version-pinned projects retain their current runtime.";
    if (kind === "container")
        return "The Compose image pin will be updated and the selected service recreated.";
    return "Required dependencies may also be updated.";
}

/**
 * Refresh one target before presenting its exact current version for approval.
 * @param props - Selected source and package, deployment-owned target and close callback.
 * @returns A cancellable confirmation disabled until the common worker check succeeds.
 */
export function UpdateDialog({
    item,
    source,
    target,
    onClose,
}: {
    readonly source: string;
    readonly item: UpdateItem;
    readonly target: string;
    readonly onClose: () => void;
}) {
    const [requestId] = useState(() => crypto.randomUUID());
    const query = useQuery({
        queryKey: ["operations", "updates", "single", target, item.id, requestId],
        queryFn: async ({ signal }) => {
            await prepareUpdate({ target, requestId }, signal);
            return api.updates.plan.query({ target, item: item.id }, { signal });
        },
        // Each dialog reviews one snapshot. Submission checks its revision again.
        staleTime: "static",
        gcTime: 0,
        retry: false,
    });
    const operation = useJobOperation(
        (input: ToolContracts["ops_updates_request"]["input"], signal) =>
            api.updates.request.mutate(input, { signal })
    );
    const plan = query.data;
    const changed =
        plan &&
        (plan.source !== source ||
            plan.item.id !== item.id ||
            plan.control.target !== target);
    const name = plan ? plan.item.name + " on " + plan.sourceLabel : item.name;
    let description = "";
    let confirmLabel = item.id === "ha:os" ? "Update and restart VM" : "Update";
    if (plan?.control.latestOnly) {
        description = `The latest release is currently ${updateVersion(plan.item, "available")}. If a newer release is available when installation starts, Home Assistant can install it, including a major upgrade.`;
        confirmLabel = "Install latest";
    } else if (plan) {
        description = `Install ${updateVersion(plan.item, "available")}. ${installationDescription(plan.item)}${plan.control.change === "major" ? " This is a major upgrade." : ""}`;
    }
    const disabled =
        query.isPending ||
        query.isFetching ||
        query.isError ||
        changed ||
        !plan?.control.allowed;
    return (
        <ConfirmDialog
            title={
                plan?.control.latestOnly
                    ? `Install the latest ${plan.item.name} release on ${plan.sourceLabel}?`
                    : `Update ${name}?`
            }
            description={description}
            confirmLabel={confirmLabel}
            confirmDisabled={disabled}
            variant={plan?.control.change === "major" ? "danger" : "primary"}
            onClose={onClose}
            onConfirm={async () => {
                if (disabled || !plan)
                    throw new Error("The current update plan is not ready.");
                await operation.mutateAsync({
                    target,
                    item: plan.item.id,
                    revision: plan.control.revision,
                    ...(plan.control.latestOnly ? { installLatest: true as const } : {}),
                    requestId,
                });
                onClose();
            }}
        >
            {(query.isPending || query.isFetching) && (
                <LoadingState label="Reading current package versions and preparing the update plan…" />
            )}
            {query.isError && <ErrorNotice error={query.error} />}
            {changed && (
                <Notice tone="warning">
                    The target changed. Close this dialog and check the source again.
                </Notice>
            )}
            {plan?.control.reason && (
                <p className="text-sm text-primary-400">{plan.control.reason}</p>
            )}
        </ConfirmDialog>
    );
}
