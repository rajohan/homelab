import type { SecurityStatus } from "@homelab/contracts/security";
import { Checkbox, ConfirmDialog, DetailFacts, Notice, Timestamp } from "@homelab/ui";
import { useState } from "react";

import { ReasonField } from "./ReasonField";
import { listNames } from "./securityRows";
import { useRequest } from "./useRequest";
import { useSecurityChange } from "./useSecurityChange";

/** Confirm the trial actually reviewed, including any selected apps without public evidence.
 * @param props - The latest trial, whether new actions are locked and the close action.
 * @returns The blocking scope and the outside requests reported for each app.
 */
export function ConfirmBlockDialog({
    status,
    disabled,
    ended,
    onClose,
}: {
    readonly status: SecurityStatus;
    readonly disabled: boolean;
    readonly ended: boolean;
    readonly onClose: () => void;
}) {
    const request = useRequest();
    const [reason, setReason] = useState("");
    const [{ revision, installation }] = useState({
        revision: status.revision,
        installation: status.installation,
    });
    const [acknowledged, setAcknowledged] = useState<string>();
    const change = useSecurityChange();
    const { terms, administration } = status;
    const started = Date.parse(terms?.since ?? "");
    const route = terms?.routeConfirmedAt;
    const routeConfirmed = route && Date.parse(route) >= started;
    const reachable =
        administration &&
        administration.failure === null &&
        Date.parse(administration.checkedAt) >= started;
    const tried = terms?.tried ?? [];
    const complete =
        terms &&
        terms.hosts.length === tried.length &&
        terms.hosts.every((host) => tried.some((row) => row.host === host));
    const untried = tried
        .filter((row) => row.answered + row.redirected === 0)
        .map((row) => row.host);
    const proven = tried.length > untried.length;
    const changed =
        installation !== status.installation || revision !== status.revision || ended;
    const untested = untried.join(", ");
    return (
        <ConfirmDialog
            title="Keep blocking?"
            description="Confirm only after testing the dashboard and selected apps from outside your network."
            confirmLabel="Keep blocking"
            variant="danger"
            confirmDisabled={
                changed ||
                disabled ||
                !complete ||
                !routeConfirmed ||
                !reachable ||
                !reason.trim() ||
                !proven ||
                (untried.length > 0 && acknowledged !== untested)
            }
            onClose={onClose}
            onConfirm={async () => {
                await request.run(() =>
                    change.mutateAsync({
                        requestId: request.requestId,
                        change: {
                            action: "confirm",
                            reason: reason.trim(),
                            revision,
                            untried,
                        },
                    })
                );
                onClose();
            }}
        >
            {changed || !complete ? (
                <Notice tone="warning">
                    {changed
                        ? "This trial has ended or changed. Check the current mode."
                        : "Waiting for Edge to report all selected apps."}
                </Notice>
            ) : (
                <>
                    <DetailFacts
                        layout="list"
                        items={[
                            {
                                label: "Trial ends",
                                value: terms.deadline ? (
                                    <Timestamp value={terms.deadline} />
                                ) : (
                                    "Unknown"
                                ),
                            },
                            {
                                label: "External lists",
                                value: listNames(status, terms.lists),
                                ...(terms.lists.length > 0
                                    ? {
                                          detail: "Entries remain blocked until removed or expired.",
                                      }
                                    : {}),
                            },
                            {
                                label: "Local blocks",
                                value: terms.banMinutes + " min per address",
                            },
                            {
                                label: "Block route",
                                value: routeConfirmed ? (
                                    <Timestamp value={route} />
                                ) : (
                                    "Not confirmed"
                                ),
                            },
                            {
                                label: "Auth and Dashboard routes",
                                value: reachable ? (
                                    <Timestamp value={administration.checkedAt} />
                                ) : (
                                    "Not verified"
                                ),
                            },
                        ]}
                    />
                    <div className="space-y-2">
                        <h3 className="text-sm font-medium">External traffic by app</h3>
                        <ul className="divide-y divide-primary-700 rounded-xl border border-primary-700 bg-surface-card text-sm">
                            {tried.map((row) => (
                                <li key={row.host} className="space-y-1 px-3 py-2">
                                    <span className="font-medium">{row.host}</span>
                                    <p
                                        className={
                                            row.answered + row.redirected
                                                ? "text-xs text-primary-300"
                                                : "text-xs text-amber-300"
                                        }
                                    >
                                        {row.answered + row.redirected
                                            ? row.answered +
                                              " answered · " +
                                              row.redirected +
                                              " redirected"
                                            : "No external response"}
                                        {row.inside > 0 &&
                                            " · " + row.inside + " internal"}
                                    </p>
                                </li>
                            ))}
                        </ul>
                    </div>
                    {!proven && (
                        <Notice tone="warning">
                            At least one selected app must respond to an external request.
                        </Notice>
                    )}
                    {proven && untried.length > 0 && (
                        <Checkbox
                            label={"Keep blocking on untested apps: " + untested}
                            checked={acknowledged === untested}
                            onChange={(checked) =>
                                setAcknowledged(checked ? untested : undefined)
                            }
                        >
                            Keep blocking on untested apps ({untested}).
                        </Checkbox>
                    )}
                    <ReasonField value={reason} onChange={setReason} />
                </>
            )}
        </ConfirmDialog>
    );
}
