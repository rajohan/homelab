import type { SecurityStatus } from "@homelab/contracts/security";
import { ConfirmDialog, DetailFacts, Timestamp } from "@homelab/ui";
import { useState } from "react";

import { ReasonField } from "./ReasonField";
import { useRequest } from "./useRequest";
import { useSecurityChange } from "./useSecurityChange";

/** Keep blocking after the trial, once administration and real traffic were checked.
 * @param props - The status of the running trial and the action that closes the dialog.
 * @returns A confirmation showing the scope, the deadline and what Edge measured so far.
 */
export function ConfirmBlockDialog({
    status,
    onClose,
}: {
    readonly status: SecurityStatus;
    readonly onClose: () => void;
}) {
    const request = useRequest();
    const [reason, setReason] = useState("");
    const change = useSecurityChange();
    const terms = status.terms;
    return (
        <ConfirmDialog
            title="Keep blocking?"
            description="Confirm only after you have opened the dashboard and one public app from outside. Edge refuses the confirmation unless Traefik has served real requests on the selected names during the trial."
            confirmLabel="Keep blocking"
            variant="danger"
            confirmDisabled={!terms || reason.trim().length === 0}
            onClose={onClose}
            onConfirm={async () => {
                await request.run(() =>
                    change.mutateAsync({
                        requestId: request.requestId,
                        change: {
                            action: "confirm",
                            reason: reason.trim(),
                            revision: status.revision,
                        },
                    })
                );
                onClose();
            }}
        >
            {terms && (
                <DetailFacts
                    layout="row"
                    items={[
                        { label: "Names", value: terms.hosts.join(", ") },
                        {
                            label: "One address stays blocked",
                            value: terms.banMinutes + " minutes",
                        },
                        {
                            label: "Trial ends",
                            value: terms.deadline ? (
                                <Timestamp value={terms.deadline} />
                            ) : (
                                "Not reported"
                            ),
                        },
                        {
                            label: "Administration last verified",
                            value: terms.verifiedAt ? (
                                <Timestamp value={terms.verifiedAt} />
                            ) : (
                                "Not verified"
                            ),
                        },
                        {
                            label: "Requests served during the trial",
                            value: String(terms.served),
                        },
                    ]}
                />
            )}
            <ReasonField value={reason} onChange={setReason} />
        </ConfirmDialog>
    );
}
