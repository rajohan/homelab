import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { ConfirmDialog, DetailFacts, Notice } from "@homelab/ui";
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
    current,
    onClose,
}: {
    readonly change: ConfigurationChange;
    readonly critical: boolean;
    readonly current: boolean;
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
            confirmDisabled={!current || !change.checkedAt}
            variant={text.danger ? "danger" : "primary"}
            onClose={onClose}
            onConfirm={async () => {
                if (!current || !change.checkedAt) return;
                await operation.mutateAsync({
                    checkedAt: change.checkedAt,
                    target: change.source,
                    action: change.action,
                    ...(change.item === undefined ? {} : { item: change.item }),
                    requestId,
                });
                onClose();
            }}
        >
            {!current && (
                <Notice tone="warning" urgent>
                    The report changed or expired. Close this window and review a current
                    check.
                </Notice>
            )}
            {current && change.catalogMatch !== true && (
                <Notice tone="warning">
                    {change.catalogMatch === false
                        ? "The installed catalog differs from the target release."
                        : "The installed catalog could not be matched to this release."}{" "}
                    This action uses the installed host tool.
                </Notice>
            )}
            {(change.action === "applyGuarded" || change.action === "restore") && (
                <DetailFacts items={[{ label: "File", value: change.item }]} />
            )}
            {change.changes && current && (
                <ul
                    aria-label="Reviewed changes"
                    className="space-y-1 text-sm wrap-anywhere text-primary-200"
                >
                    {change.changes.map((item) => (
                        <li key={item}>{item}</li>
                    ))}
                </ul>
            )}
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
