import type { SecurityStatus } from "@homelab/contracts/security";
import {
    ActionGroup,
    Badge,
    Button,
    DetailFacts,
    DetailSection,
    Inspector,
    Notice,
    Timestamp,
} from "@homelab/ui";
import { Globe, ListChecks, Plug, RefreshCw, Unplug } from "lucide-react";
import { useState } from "react";

import { AskMira } from "../operator/AskMira";
import { ChangeDialog } from "./ChangeDialog";
import { EdgeCommand } from "./EdgeCommand";
import { listConnection } from "./securityRows";

const dialogs = {
    connect: {
        title: "Connect to CrowdSec?",
        description:
            "Register Edge with the Central API to receive the free community list. Connecting alone does not enable blocking.",
        confirmLabel: "Connect",
    },
    reconnect: {
        title: "Reconnect to CrowdSec?",
        description:
            "CrowdSec restarts and detection pauses briefly. Lists may wait until the next sync.",
        confirmLabel: "Reconnect",
    },
    disconnect: {
        title: "Disconnect from CrowdSec?",
        description:
            "Remove the local registration and stop list-based blocking. Local detections and blocks stay active.",
        confirmLabel: "Disconnect",
    },
} as const;

/** Manage Edge's optional connection to the Central API separately from blocking.
 * @param props - The reported registration, access and freshness, and the panel's close action.
 * @returns List totals, sharing status, and the actions for this registration.
 */
export function SecurityNetwork({
    central,
    checkedAt,
    controls,
    unavailable,
    onClose,
}: {
    readonly central: SecurityStatus["central"];
    readonly checkedAt: string;
    readonly controls: boolean;
    readonly unavailable: boolean;
    readonly onClose: () => void;
}) {
    const [dialog, setDialog] = useState<keyof typeof dialogs>();
    const [connection] = listConnection(central);
    const sharingProblem = central.sharingOff === false ? "Check settings" : "Unknown";
    const account = central.enrolled ? central.plan || "Enrolled" : "Not enrolled";
    return (
        <Inspector
            title="External lists"
            icon={Globe}
            returnTo="security"
            navigation={
                <AskMira
                    subject={{
                        kind: "security check",
                        name: "External lists",
                        host: "edge",
                        service: "CrowdSec",
                        at: checkedAt,
                        status: unavailable ? "Unknown" : connection,
                    }}
                />
            }
            titleAccessory={
                unavailable ? <Badge tone="warning">Last known</Badge> : undefined
            }
            onClose={onClose}
            footer={
                <ActionGroup>
                    {central.registered ? (
                        <>
                            <Button
                                icon={Unplug}
                                variant="secondary"
                                disabled={!controls}
                                onClick={() => setDialog("disconnect")}
                            >
                                Disconnect
                            </Button>
                            <Button
                                icon={RefreshCw}
                                variant="secondary"
                                disabled={!controls}
                                onClick={() => setDialog("reconnect")}
                            >
                                Reconnect
                            </Button>
                        </>
                    ) : (
                        <Button
                            icon={Plug}
                            disabled={!controls}
                            onClick={() => setDialog("connect")}
                        >
                            Connect
                        </Button>
                    )}
                </ActionGroup>
            }
        >
            <div className="space-y-4 wrap-anywhere">
                <DetailSection icon={Globe} title="CrowdSec" framed={false}>
                    {central.registered ? (
                        <DetailFacts
                            layout="list"
                            items={[
                                { label: "Central API", value: connection },
                                { label: "Console", value: account },
                                {
                                    label: "Signal sharing",
                                    value:
                                        central.sharingOff === true
                                            ? "Off"
                                            : sharingProblem,
                                },
                            ]}
                        />
                    ) : (
                        <p className="text-sm text-primary-300">
                            Local detection only. Connect to receive the free community
                            list.
                        </p>
                    )}
                </DetailSection>
                {connection === "Offline" && !unavailable && (
                    <Notice tone="warning">
                        CrowdSec will retry the connection automatically.
                    </Notice>
                )}
                {central.sharingOff !== true && central.registered && (
                    <Notice tone="warning">
                        Signal sharing is unverified. Check the host files on Edge.
                    </Notice>
                )}
                {central.registered && (
                    <DetailSection icon={ListChecks} title="List updates">
                        <DetailFacts
                            layout="list"
                            items={[
                                {
                                    label: "Local check",
                                    value: central.readAt ? (
                                        <Timestamp value={central.readAt} />
                                    ) : (
                                        "Not yet read"
                                    ),
                                },
                                { label: "List downloads", value: "About every 2 hours" },
                                { label: "Lists on Edge", value: central.sources.length },
                                {
                                    label: "IP entries",
                                    value: central.sources
                                        .reduce((sum, row) => sum + row.addresses, 0)
                                        .toLocaleString("en"),
                                },
                                {
                                    label: "Blocking",
                                    value:
                                        central.enforced.toLocaleString("en") +
                                        " / " +
                                        central.limit.toLocaleString("en"),
                                },
                            ]}
                        />
                    </DetailSection>
                )}
                {central.registered && !central.enrolled && (
                    <details className="group rounded-xl border border-primary-700 bg-surface-card text-sm">
                        <summary className="cursor-pointer p-3 font-medium">
                            Add Console subscriptions
                        </summary>
                        <div className="space-y-2 px-3 pb-3 text-primary-300">
                            <p>
                                Run on Edge, accept the link in CrowdSec Console, then
                                choose Reconnect here.
                            </p>
                            <EdgeCommand action="enroll" />
                        </div>
                    </details>
                )}
            </div>
            {dialog && (
                <ChangeDialog
                    {...dialogs[dialog]}
                    disabled={!controls || (dialog === "connect") === central.registered}
                    change={{
                        action: dialog === "disconnect" ? "disconnect" : "connect",
                    }}
                    onClose={() => setDialog(undefined)}
                >
                    {dialog === "connect" && (
                        <Notice tone="neutral">
                            CrowdSec receives Edge’s registration credentials, public IP,
                            version and rule names. The worker downloads a monthly DB-IP
                            table. Neither provider receives client IPs or logs.
                        </Notice>
                    )}
                    {dialog === "disconnect" && (
                        <Notice tone="neutral">
                            The device may remain in CrowdSec Console.
                        </Notice>
                    )}
                </ChangeDialog>
            )}
        </Inspector>
    );
}
