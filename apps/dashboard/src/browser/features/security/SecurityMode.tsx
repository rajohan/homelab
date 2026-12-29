import type { SecurityOverview } from "@homelab/contracts/security";
import { Badge, Button, Notice, OpenArrow, SectionHeader, Timestamp } from "@homelab/ui";
import {
    Check,
    Globe,
    Shield,
    ShieldAlert,
    SlidersHorizontal,
    Undo2,
} from "lucide-react";
import { useState } from "react";

import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { AskMira } from "../operator/AskMira";
import { ActivateDialog } from "./ActivateDialog";
import { ConfirmBlockDialog } from "./ConfirmBlockDialog";
import { EarlierChoices } from "./EarlierChoices";
import { EdgeCommand } from "./EdgeCommand";
import { LastChange } from "./LastChange";
import { ObserveDialog } from "./ObserveDialog";
import { ProtectionDetails } from "./ProtectionDetails";
import { SecurityGap } from "./SecurityGap";
import { SecurityNetwork } from "./SecurityNetwork";
import { listConnection, modeLabels, modeTones } from "./securityRows";

/** Keep the reported mode and a way back to Observe visible even when a check fails.
 * @param props - Worker status and whether the last observation is trustworthy.
 * @returns Mode controls, exceptions and links to the two detail panels.
 */
export function SecurityMode({
    overview,
    unavailable,
    trialExpired,
    controls,
}: {
    readonly overview: SecurityOverview;
    readonly unavailable: boolean;
    readonly trialExpired: boolean;
    readonly controls: boolean;
}) {
    const [dialog, setDialog] = useState<"activate" | "confirm" | "observe">();
    const [panel, open] = useInspectorSelection<"mode" | "network">();
    const status = overview.status;
    if (!status) return null;
    const { actual, terms, policy, requested, returned, divergence, health, central } =
        status;
    const label = modeLabels[actual];
    const pending = actual === "observe" && Boolean(policy);
    const canStop = actual !== "observe" || pending || Boolean(health.lingeringSince);
    const offerTrial =
        actual === "observe" && status.setup.complete && !health.lingeringSince;
    const canStart =
        offerTrial &&
        controls &&
        health.missing.length === 0 &&
        !divergence?.waiting.length;
    const returnedLast =
        returned && (!requested || Date.parse(returned.at) >= Date.parse(requested.at));
    const earlier =
        overview.kept &&
        status.installation &&
        overview.kept.installation !== status.installation
            ? overview.kept
            : undefined;
    const uncertain = unavailable || trialExpired || Boolean(health.lingeringSince);
    const mode =
        actual === "observe" && !status.setup.complete ? "Setup required" : label;
    const [connection, connectionTone] = listConnection(central);
    const issue =
        overview.answered === false ? "Edge did not respond." : "Status is stale.";
    const failed =
        overview.change?.refused ||
        overview.change?.measured?.checks?.some((check) => !check.ok);
    const showMissing =
        actual === "observe" &&
        status.setup.complete &&
        !divergence &&
        !status.emergencyStop &&
        health.missing.length > 0;
    return (
        <>
            <div className="space-y-3 p-4 sm:px-5">
                <div className="flex flex-wrap items-center justify-end gap-2">
                    <div className="grid min-h-11 min-w-[min(100%,16rem)] flex-1 content-center">
                        <SectionHeader
                            icon={Shield}
                            title="Edge security"
                            order={
                                <div className="flex h-6 shrink-0 items-center self-start">
                                    <AskMira
                                        subject={{
                                            kind: "security check",
                                            name: "Edge security",
                                            service: "CrowdSec",
                                            host: "edge",
                                            status: uncertain ? "Unknown" : mode,
                                            at: status.checkedAt,
                                        }}
                                    />
                                </div>
                            }
                            badge={
                                <Badge tone={uncertain ? "warning" : modeTones[actual]}>
                                    {uncertain ? "Unknown" : mode}
                                </Badge>
                            }
                        />
                    </div>
                    {(canStop || status.setup.complete) && (
                        <div className="security-actions flex flex-wrap justify-end gap-2">
                            {canStop && (
                                <Button
                                    size="field"
                                    icon={Undo2}
                                    variant="secondary"
                                    disabled={!overview.controls}
                                    onClick={() => setDialog("observe")}
                                >
                                    {pending ? "Stay in Observe" : "Return to Observe"}
                                </Button>
                            )}
                            {offerTrial && (
                                <Button
                                    size="field"
                                    icon={ShieldAlert}
                                    variant="secondary"
                                    disabled={!canStart}
                                    onClick={() => setDialog("activate")}
                                >
                                    Start blocking trial
                                </Button>
                            )}
                            {actual === "trial" && (
                                <Button
                                    size="field"
                                    icon={Check}
                                    disabled={!controls}
                                    onClick={() => setDialog("confirm")}
                                >
                                    Keep blocking
                                </Button>
                            )}
                        </div>
                    )}
                </div>
                {unavailable && (
                    <Notice tone="warning">
                        {overview.configured ? issue : "Worker offline."} Last reported{" "}
                        {label} <Timestamp value={status.checkedAt} />.
                    </Notice>
                )}
                {health.lingeringSince && (
                    <Notice tone="danger">
                        Traefik may still be blocking. Run on Edge to stop it.
                        <EdgeCommand action="off" />
                    </Notice>
                )}
                {divergence && <SecurityGap gap={divergence} />}
                {status.emergencyStop && (
                    <Notice tone="warning">
                        Emergency stop active. A new trial is required.
                    </Notice>
                )}
                {trialExpired && !unavailable && (
                    <Notice tone="warning">
                        Trial ended. Waiting for Edge to confirm the mode.
                    </Notice>
                )}
                {actual === "trial" &&
                    terms?.deadline &&
                    !unavailable &&
                    !trialExpired && (
                        <Notice tone="warning">
                            Trial ends <Timestamp value={terms.deadline} />. Test the
                            dashboard and a selected app from outside your network.
                        </Notice>
                    )}
                {actual === "observe" &&
                    returned &&
                    returnedLast &&
                    !divergence &&
                    !status.emergencyStop && (
                        <Notice tone="neutral">
                            Returned to Observe <Timestamp value={returned.at} />.{" "}
                            {returned.reason}
                        </Notice>
                    )}
                {showMissing && (
                    <Notice tone="warning">
                        {health.missing.map((item) => (
                            <p key={item}>{item}</p>
                        ))}
                    </Notice>
                )}
                {overview.busy && <Notice tone="neutral">Applying changes…</Notice>}
                {earlier && status.setup.complete && (
                    <EarlierChoices kept={earlier} controls={controls} />
                )}
                {failed && overview.change && <LastChange change={overview.change} />}
                {central.sharingOff === false && (
                    <Notice tone="danger">
                        CrowdSec sharing settings changed. Check the configuration on
                        Edge.
                    </Notice>
                )}
                {central.registered && central.failedAt && (
                    <Notice tone="warning">
                        List refresh failed <Timestamp value={central.failedAt} />.
                        Existing entries remain until expiry.
                    </Notice>
                )}
            </div>
            <div className="security-links">
                <button
                    type="button"
                    aria-pressed={panel === "mode"}
                    onClick={() => open("mode")}
                >
                    <SlidersHorizontal size={20} aria-hidden="true" />
                    <span>Mode details</span>
                    <Timestamp
                        className="text-xs text-primary-400"
                        value={status.checkedAt}
                    />
                    <OpenArrow />
                </button>
                <button
                    type="button"
                    aria-pressed={panel === "network"}
                    onClick={() => open("network")}
                >
                    <Globe size={20} aria-hidden="true" />
                    <span>External lists</span>
                    <Badge tone={unavailable ? "neutral" : connectionTone}>
                        {unavailable ? "Unknown" : connection}
                    </Badge>
                    <OpenArrow />
                </button>
            </div>
            {panel === "mode" && (
                <ProtectionDetails
                    status={status}
                    change={overview.change}
                    unavailable={uncertain}
                    onClose={() => open(undefined)}
                />
            )}
            {panel === "network" && (
                <SecurityNetwork
                    central={central}
                    checkedAt={status.checkedAt}
                    controls={controls}
                    unavailable={unavailable}
                    onClose={() => open(undefined)}
                />
            )}
            {dialog === "activate" && (
                <ActivateDialog
                    status={status}
                    kept={overview.kept ?? undefined}
                    disabled={!canStart}
                    onClose={() => setDialog(undefined)}
                />
            )}
            {dialog === "confirm" && (
                <ConfirmBlockDialog
                    status={status}
                    disabled={!controls}
                    ended={trialExpired || actual !== "trial"}
                    onClose={() => setDialog(undefined)}
                />
            )}
            {dialog === "observe" && (
                <ObserveDialog pending={pending} onClose={() => setDialog(undefined)} />
            )}
        </>
    );
}
