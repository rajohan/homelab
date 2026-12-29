import type { SecurityStatus } from "@homelab/contracts/security";
import { Checkbox, ConfirmDialog, DetailFacts, Notice, Timestamp } from "@homelab/ui";
import { useState } from "react";

import { ReasonField } from "./ReasonField";
import { useRequest } from "./useRequest";
import { useSecurityChange } from "./useSecurityChange";

/** Keep blocking after the trial, once administration and real traffic were checked.
 * @param props - The status of the running trial and the action that closes the dialog.
 * @returns A confirmation showing, for each selected name, what Traefik answered to requests from outside the homelab.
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
    const [acknowledged, setAcknowledged] = useState(false);
    const change = useSecurityChange();
    const terms = status.terms;
    const tried = terms?.tried ?? [];
    const untried = tried
        .filter((row) => row.answered + row.redirected === 0)
        .map((row) => row.host);
    const proven = tried.length - untried.length;
    return (
        <ConfirmDialog
            title="Keep blocking?"
            description="Confirm only after you have opened the dashboard and the public apps from outside the homelab, for example on mobile data. Edge counts what Traefik answered on each selected name. A request from inside the homelab, a refused request and an error are no evidence."
            confirmLabel="Keep blocking"
            variant="danger"
            confirmDisabled={
                !terms ||
                reason.trim().length === 0 ||
                proven === 0 ||
                (untried.length > 0 && !acknowledged)
            }
            onClose={onClose}
            onConfirm={async () => {
                await request.run(() =>
                    change.mutateAsync({
                        requestId: request.requestId,
                        change: {
                            action: "confirm",
                            reason: reason.trim(),
                            revision: status.revision,
                            untried,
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
                        ...tried.map((row) => ({
                            label: row.host,
                            value:
                                row.answered + row.redirected === 0
                                    ? "Not asked for from outside"
                                    : row.answered +
                                      " answered from outside" +
                                      (row.redirected
                                          ? " · " + row.redirected + " redirected"
                                          : ""),
                            detail:
                                row.inside +
                                " from inside the homelab, which do not count",
                        })),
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
                            label: "Block route last confirmed",
                            value: terms.routeConfirmedAt ? (
                                <Timestamp value={terms.routeConfirmedAt} />
                            ) : (
                                "Not confirmed"
                            ),
                        },
                    ]}
                />
            )}
            {proven === 0 && (
                <Notice tone="warning">
                    Nobody outside the homelab has asked for a selected name during the
                    trial yet. Open one of the apps from outside, then confirm before the
                    trial ends.
                </Notice>
            )}
            {proven > 0 && untried.length > 0 && (
                <Checkbox
                    label="Keep blocking on the names nobody asked for from outside"
                    checked={acknowledged}
                    onChange={setAcknowledged}
                >
                    Nobody outside the homelab asked for {untried.join(", ")} during the
                    trial. Keep blocking there without that check.
                </Checkbox>
            )}
            <ReasonField value={reason} onChange={setReason} />
        </ConfirmDialog>
    );
}
