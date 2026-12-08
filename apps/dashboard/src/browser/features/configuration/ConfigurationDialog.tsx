import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { ConfirmDialog } from "@homelab/ui";
import { useState } from "react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";
import { type ConfigurationChange, describeChange } from "./configurationChange";

/**
 * Confirm one host configuration change with shared security verification and job activity.
 * @param props - The reviewed change and the modal lifecycle.
 * @returns A confirmation that names the host and the file, unit or account.
 */
export function ConfigurationDialog({
    change,
    critical,
    onClose,
}: {
    readonly change: ConfigurationChange;
    readonly critical: boolean;
    readonly onClose: () => void;
}) {
    const [requestId] = useState(() => crypto.randomUUID());
    const operation = useJobOperation(
        (input: ToolContracts["ops_updates_configurationRequest"]["input"], signal) =>
            api.updates.configurationRequest.mutate(input, { signal })
    );
    const text = describeChange(change);
    return (
        <ConfirmDialog
            title={text.title}
            description={text.description}
            confirmLabel={text.confirmLabel}
            variant={text.danger ? "danger" : "primary"}
            onClose={onClose}
            onConfirm={async () => {
                await operation.mutateAsync({
                    target: change.source,
                    action: change.action,
                    ...(change.item === undefined ? {} : { item: change.item }),
                    requestId,
                });
                onClose();
            }}
        >
            <p className="text-sm text-primary-300">
                {critical
                    ? "This host shares a critical service with another host. That host has to answer before anything changes, and the two never change at the same time. "
                    : ""}
                The job continues under Jobs, and the host is checked again when it
                finishes.
            </p>
        </ConfirmDialog>
    );
}
