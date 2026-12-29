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

import { ActivateDialog } from "./ActivateDialog";
import { ConfirmBlockDialog } from "./ConfirmBlockDialog";
import { EarlierChoices } from "./EarlierChoices";
import { LastChange } from "./LastChange";
import { ObserveDialog } from "./ObserveDialog";
import { SecurityGap } from "./SecurityGap";
import { who } from "./securityRows";

const modes = {
    observe: ["Observe", "neutral", "Detections are recorded. Nothing is refused."],
    trial: [
        "Blocking on trial",
        "warning",
        "New detections block on the selected names until the trial ends.",
    ],
    block: ["Blocking", "danger", "New detections block on the selected names."],
} as const;

/** Put terms of blocking in one line.
 * @param terms - The names, lists and time per address.
 * @returns The names, how many lists, and the minutes one address stays blocked.
 */
function scope(terms: {
    readonly hosts: readonly string[];
    readonly lists: readonly string[];
    readonly banMinutes: number;
}) {
    const lists = terms.lists.length;
    return (
        terms.hosts.join(", ") +
        (lists ? " · " + lists + (lists === 1 ? " list" : " lists") : "") +
        " · " +
        terms.banMinutes +
        " minutes per address"
    );
}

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
    const { terms, policy, requested, returned, divergence, health } = status;
    const ready = overview.controls && !overview.busy;
    // Confirmed terms while Edge is in Observe mean blocking comes back by itself.
    const pending = status.actual === "observe" && Boolean(policy);
    const fresh = ready && !unavailable;
    const returnedLast =
        returned && (!requested || Date.parse(returned.at) >= Date.parse(requested.at));
    const earlier =
        overview.kept &&
        status.installation &&
        overview.kept.installation !== status.installation
            ? overview.kept
            : undefined;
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
                                    disabled={
                                        !fresh ||
                                        health.missing.length > 0 ||
                                        !status.setup.complete
                                    }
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
                            {(status.actual !== "observe" || pending) && (
                                <Button
                                    size="sm"
                                    icon={Undo2}
                                    variant="secondary"
                                    disabled={!overview.controls}
                                    onClick={() => setDialog("observe")}
                                >
                                    {pending ? "Stay in Observe…" : "Return to Observe…"}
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
                            label: "Wanted",
                            value: requested ? (
                                <>
                                    {modes[requested.mode][0]} ·{" "}
                                    <Timestamp value={requested.at} />
                                </>
                            ) : (
                                "Nothing requested"
                            ),
                            ...(requested ? { detail: who(requested.actor, true) } : {}),
                        },
                        {
                            label: "Confirmed terms",
                            value: policy ? scope(policy) : "None",
                            detail: policy
                                ? "Confirmed by " +
                                  who(policy.actor, true) +
                                  ". Edge resumes them by itself after an ordinary restart."
                                : "Blocking never comes back by itself without terms an operator confirmed after a trial.",
                        },
                        {
                            label: "Scope now",
                            value: terms ? scope(terms) : "No name is blocked",
                            detail: "Administration, Auth, the dashboard, SSH, DNS and internal traffic are never blocked.",
                        },
                        {
                            label: "Last contact with Edge",
                            value: <Timestamp value={status.checkedAt} />,
                            detail: "Edge returns to Observe after five minutes without contact and resumes confirmed terms when contact is back.",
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
                    {overview.answered === false &&
                        " Edge did not answer the newest read."}
                </Notice>
            )}
            {divergence && <SecurityGap gap={divergence} />}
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
            {status.actual === "observe" && returned && returnedLast && !divergence && (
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
                <Notice tone="neutral">
                    A security change is in progress. A return to Observe is accepted
                    meanwhile and carried out as soon as that change ends.
                </Notice>
            )}
            {earlier && status.setup.complete && (
                <EarlierChoices kept={earlier} controls={fresh} />
            )}
            {overview.change && <LastChange change={overview.change} />}
            {dialog === "activate" && (
                <ActivateDialog
                    status={status}
                    kept={overview.kept ?? undefined}
                    onClose={() => setDialog(undefined)}
                />
            )}
            {dialog === "confirm" && (
                <ConfirmBlockDialog
                    status={status}
                    onClose={() => setDialog(undefined)}
                />
            )}
            {dialog === "observe" && (
                <ObserveDialog pending={pending} onClose={() => setDialog(undefined)} />
            )}
        </div>
    );
}
