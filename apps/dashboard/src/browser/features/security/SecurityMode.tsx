import type { SecurityOverview } from "@homelab/contracts/security";
import {
    ActionGroup,
    Badge,
    Button,
    DetailFacts,
    DetailSection,
    Notice,
    Timestamp,
} from "@homelab/ui";
import { Check, Shield, ShieldAlert, Undo2 } from "lucide-react";
import { useState } from "react";

import { formatJobActor } from "../jobs/jobPresentation";
import { ActivateDialog } from "./ActivateDialog";
import { ConfirmBlockDialog } from "./ConfirmBlockDialog";
import { LastChange } from "./LastChange";
import { ObserveDialog } from "./ObserveDialog";

const modes = {
    observe: ["Observe", "neutral", "Detections are recorded. Nothing is refused."],
    trial: [
        "Blocking on trial",
        "warning",
        "New detections block on the selected names until the trial ends.",
    ],
    block: ["Blocking", "danger", "New detections block on the selected names."],
} as const;

/** The one place where the mode is shown and changed.
 * @param props - The stored overview and whether it is too old to act on.
 * @returns What Traefik enforces now apart from what was asked for, the last contact, and the controls the mode allows.
 */
export function SecurityMode({
    overview,
    unavailable,
}: {
    readonly overview: SecurityOverview;
    readonly unavailable: boolean;
}) {
    const [dialog, setDialog] = useState<"activate" | "confirm" | "observe">();
    const status = overview.status;
    if (!status) return null;
    const [label, tone, meaning] = modes[status.actual];
    const { terms, requested, returned, health } = status;
    const ready = overview.controls && !overview.busy;
    const fresh = ready && !unavailable;
    const returnedLast =
        returned && (!requested || Date.parse(returned.at) >= Date.parse(requested.at));
    return (
        <div className="space-y-3 p-4 sm:p-5">
            <DetailSection
                icon={Shield}
                title="Edge security"
                framed={false}
                actions={
                    <>
                        <Badge tone={unavailable ? "neutral" : tone}>
                            {unavailable ? "Last known: " + label : label}
                        </Badge>
                        <ActionGroup stretch={false}>
                            {status.actual === "observe" && (
                                <Button
                                    size="sm"
                                    icon={ShieldAlert}
                                    variant="secondary"
                                    disabled={!fresh || health.missing.length > 0}
                                    onClick={() => setDialog("activate")}
                                >
                                    Start blocking trial…
                                </Button>
                            )}
                            {status.actual === "trial" && (
                                <Button
                                    size="sm"
                                    icon={Check}
                                    disabled={!fresh}
                                    onClick={() => setDialog("confirm")}
                                >
                                    Keep blocking…
                                </Button>
                            )}
                            {status.actual !== "observe" && (
                                <Button
                                    size="sm"
                                    icon={Undo2}
                                    variant="secondary"
                                    disabled={!ready}
                                    onClick={() => setDialog("observe")}
                                >
                                    Return to Observe…
                                </Button>
                            )}
                        </ActionGroup>
                    </>
                }
            >
                <DetailFacts
                    items={[
                        { label: "Enforced now", value: label, detail: meaning },
                        {
                            label: "Requested",
                            value: requested ? (
                                <>
                                    {modes[requested.mode][0]} ·{" "}
                                    <Timestamp value={requested.at} />
                                </>
                            ) : (
                                "Nothing requested"
                            ),
                            ...(requested
                                ? { detail: formatJobActor(requested.actor, true) }
                                : {}),
                        },
                        {
                            label: "Last contact with Edge",
                            value: <Timestamp value={status.checkedAt} />,
                            detail: "Edge returns to Observe after five minutes without contact.",
                        },
                        {
                            label: "Scope",
                            value: terms ? terms.hosts.join(", ") : "No name is blocked",
                            ...(terms
                                ? { detail: terms.banMinutes + " minutes per address" }
                                : {}),
                        },
                    ]}
                />
            </DetailSection>
            {!overview.configured && (
                <Notice tone="warning">
                    No connected worker reads Edge security. This is the last stored
                    status, and controls are off.
                </Notice>
            )}
            {overview.configured && unavailable && (
                <Notice tone="warning">
                    The status is out of date. Edge returns to Observe by itself after
                    five minutes without contact.
                </Notice>
            )}
            {health.lingeringSince && (
                <Notice tone="danger">
                    Edge removed the block route, but Traefik has not confirmed that it
                    stopped refusing. On the Edge console run{" "}
                    <code>sudo /usr/local/libexec/homelab-host edge-security off</code>{" "}
                    and follow what it prints.
                </Notice>
            )}
            {status.emergencyStop && (
                <Notice tone="warning">
                    The emergency stop was used on Edge. Blocking stays off until you turn
                    it on again here.
                </Notice>
            )}
            {status.actual === "trial" && terms?.deadline && (
                <Notice tone="warning">
                    The trial ends <Timestamp value={terms.deadline} />. Open the
                    dashboard and one public app from outside, then keep blocking. Without
                    that, Edge returns to Observe.
                </Notice>
            )}
            {status.actual === "observe" && returned && returnedLast && (
                <Notice tone="neutral">
                    Edge returned to Observe <Timestamp value={returned.at} />:{" "}
                    {returned.reason}
                </Notice>
            )}
            {status.actual === "observe" && health.missing.length > 0 && (
                <Notice tone="neutral">
                    Blocking cannot start yet:
                    <ul className="mt-1 list-disc space-y-1 ps-5">
                        {health.missing.map((item) => (
                            <li key={item}>{item}</li>
                        ))}
                    </ul>
                </Notice>
            )}
            {overview.busy && (
                <Notice tone="neutral">A security change is in progress.</Notice>
            )}
            {overview.change && <LastChange change={overview.change} />}
            {dialog === "activate" && (
                <ActivateDialog status={status} onClose={() => setDialog(undefined)} />
            )}
            {dialog === "confirm" && (
                <ConfirmBlockDialog
                    status={status}
                    onClose={() => setDialog(undefined)}
                />
            )}
            {dialog === "observe" && (
                <ObserveDialog onClose={() => setDialog(undefined)} />
            )}
        </div>
    );
}
