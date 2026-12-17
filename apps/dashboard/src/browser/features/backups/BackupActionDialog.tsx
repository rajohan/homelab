import type { BackupGroup } from "@homelab/contracts/backups";
import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { ConfirmDialog, DetailFacts, Notice, Switch, Timestamp } from "@homelab/ui";
import { useState } from "react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";

type Request = ToolContracts["ops_backups_request"]["input"];
export type BackupReview = Omit<Request["selection"], "groupId" | "operation"> & {
    operation: Exclude<Request["selection"]["operation"], "backupProtected">;
};

const actions = {
    backup: [
        "Create backup?",
        "Back up now",
        "Create one snapshot in PBS. Scheduled backups and retention stay unchanged.",
    ],
    verify: [
        "Verify snapshot?",
        "Verify",
        "PBS will check the selected snapshot again. This reads backup data and may slow other jobs.",
    ],
    protect: [
        "Protect snapshot?",
        "Protect",
        "PBS will keep this copy during automatic cleanup until its protection is removed.",
    ],
    unprotect: [
        "Remove protection?",
        "Remove protection",
        "This keeps the snapshot for now. The next cleanup can permanently delete it under the retention policy.",
    ],
} as const;

/** Confirm one precise operation, preserving its request identity across verification and retries.
 * @param props - Current group, frozen selection, freshness guard and return action.
 * @returns The shared authenticated worker confirmation with the exact affected copy.
 */
export function BackupActionDialog({
    group,
    title,
    review,
    current,
    onClose,
}: {
    readonly group: BackupGroup;
    readonly title: string;
    readonly review: BackupReview;
    readonly current: boolean;
    readonly onClose: () => void;
}) {
    const [requestId] = useState(() => crypto.randomUUID());
    const [protect, setProtect] = useState(false);
    const request = useJobOperation((input: Request, signal) =>
        api.backups.request.mutate(input, { signal })
    );
    const create = review.operation === "backup";
    const [heading, verb, description] = actions[review.operation];
    const valid = current && (!protect || group.controls?.backup);
    return (
        <ConfirmDialog
            title={heading}
            description={description}
            confirmLabel={verb}
            confirmDisabled={!valid}
            variant={review.operation === "unprotect" ? "danger" : "primary"}
            onClose={onClose}
            onConfirm={async () => {
                await request.mutateAsync({
                    requestId,
                    selection: {
                        ...review,
                        groupId: group.id,
                        operation: protect ? "backupProtected" : review.operation,
                    },
                });
                onClose();
            }}
        >
            <DetailFacts
                layout="row"
                items={[
                    { label: "Target", value: title },
                    {
                        label: "Group",
                        value: [group.datastore, group.namespace, group.name]
                            .filter(Boolean)
                            .join(" / "),
                    },
                    ...(create
                        ? []
                        : [
                              {
                                  label: "Created",
                                  value: <Timestamp value={review.createdAt} />,
                              },
                          ]),
                ]}
            />
            {create && group.controls?.backup && (
                <Switch
                    label="Protect this backup"
                    description={
                        group.name.startsWith("host/")
                            ? "Apply protection in PBS after the host backup finishes."
                            : "Keep the new snapshot during automatic cleanup."
                    }
                    checked={protect}
                    onChange={setProtect}
                    disabled={request.isPending || !current}
                />
            )}
            {create && group.name === "vm/109" && (
                <Notice tone="warning">
                    Nextcloud will enter maintenance mode while its database is prepared.
                    It resumes after the backup.
                </Notice>
            )}
            {create && group.name === "host/pve" && (
                <Notice tone="neutral">
                    The PVE recovery service also sends its recovery archive to Sentinel.
                </Notice>
            )}
            {!valid && !request.isPending && (
                <Notice tone="warning" urgent>
                    Controls are unavailable or the selection changed. Close this dialog
                    and review the latest backup.
                </Notice>
            )}
        </ConfirmDialog>
    );
}
