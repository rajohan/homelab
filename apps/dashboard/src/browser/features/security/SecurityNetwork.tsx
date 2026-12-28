import type { SecurityStatus } from "@homelab/contracts/security";
import {
    ActionGroup,
    Badge,
    Button,
    DetailFacts,
    DetailSection,
    Notice,
    Timestamp,
} from "@homelab/ui";
import { Globe, Plug, RefreshCw, Unplug } from "lucide-react";
import { useState } from "react";

import { ChangeDialog } from "./ChangeDialog";

const dialogs = {
    connect: {
        title: "Connect CrowdSec to its Central API?",
        description:
            "CrowdSec on Edge registers as a machine with CrowdSec's Central API at api.crowdsec.net and then receives the free community list. No Console account and no payment is needed.",
        confirmLabel: "Connect",
    },
    refresh: {
        title: "Refresh the connection?",
        description:
            "Edge starts CrowdSec again so that it signs in to the Central API anew and learns what the Console says about it. Detection pauses for a few seconds. Blocking does not depend on CrowdSec running.",
        confirmLabel: "Refresh connection",
    },
    disconnect: {
        title: "Disconnect from the Central API?",
        description:
            "Edge removes the registration, forgets every listed address and closes CrowdSec to the network again. Lists stop being refused at once. Blocks from Edge's own detections stay.",
        confirmLabel: "Disconnect",
    },
} as const;

/** Say how CrowdSec stands with its Central API in one word and one sentence.
 * @param central - The connection as Edge reported it.
 * @returns A badge tone, a label and what it means.
 */
function connection(central: SecurityStatus["central"]) {
    if (!central.registered)
        return [
            "neutral",
            "Local only",
            "CrowdSec reaches nothing outside Edge and receives no list.",
        ] as const;
    if (central.connected && central.reached !== false)
        return [
            "positive",
            "Signed in",
            "CrowdSec receives the community list and the lists its Console account subscribes to.",
        ] as const;
    return [
        "warning",
        "Not signed in",
        "CrowdSec could not sign in to the Central API when it last started. Detection runs without the lists, and Edge tries again by itself.",
    ] as const;
}

/** The optional connection to CrowdSec's Central API: what is connected, what it shares and what it brought.
 * @param props - The connection Edge reported and whether a change can be sent right now.
 * @returns The connection with the controls to connect, refresh and disconnect it.
 */
export function SecurityNetwork({
    central,
    controls,
}: {
    readonly central: SecurityStatus["central"];
    readonly controls: boolean;
}) {
    const [dialog, setDialog] = useState<keyof typeof dialogs>();
    const [tone, label, meaning] = connection(central);
    const addresses = central.sources.reduce((sum, row) => sum + row.addresses, 0);
    const shared = central.sharingOff === false;
    const account = central.enrolled
        ? ["Enrolled", central.plan].filter(Boolean).join(" · ")
        : "Not enrolled";
    return (
        <div className="space-y-3 px-4 pb-4 sm:px-5 sm:pb-5">
            <DetailSection
                icon={Globe}
                title="External lists"
                actions={
                    <>
                        <Badge tone={tone}>{label}</Badge>
                        <ActionGroup stretch={false}>
                            {central.registered ? (
                                <>
                                    <Button
                                        size="sm"
                                        icon={RefreshCw}
                                        variant="secondary"
                                        disabled={!controls}
                                        onClick={() => setDialog("refresh")}
                                    >
                                        Refresh connection…
                                    </Button>
                                    <Button
                                        size="sm"
                                        icon={Unplug}
                                        variant="secondary"
                                        disabled={!controls}
                                        onClick={() => setDialog("disconnect")}
                                    >
                                        Disconnect…
                                    </Button>
                                </>
                            ) : (
                                <Button
                                    size="sm"
                                    icon={Plug}
                                    variant="secondary"
                                    disabled={!controls}
                                    onClick={() => setDialog("connect")}
                                >
                                    Connect…
                                </Button>
                            )}
                        </ActionGroup>
                    </>
                }
            >
                <DetailFacts
                    items={[
                        { label: "CrowdSec Central API", value: label, detail: meaning },
                        ...(central.registered
                            ? [
                                  {
                                      label: "Console account",
                                      value: account,
                                      detail: central.enrolled
                                          ? "Lists the account subscribes to arrive with the community list."
                                          : "The community list needs no account. Subscribed lists do.",
                                  },
                                  {
                                      label: "Lists last read",
                                      value: central.readAt ? (
                                          <Timestamp value={central.readAt} />
                                      ) : (
                                          "Not read yet"
                                      ),
                                      detail:
                                          central.sources.length +
                                          " sources with " +
                                          addresses +
                                          " single addresses",
                                  },
                                  {
                                      label: "Refused now",
                                      value: central.enforced + " listed addresses",
                                      detail:
                                          "At most " +
                                          central.limit +
                                          ". A list is refused only after you select it in a blocking trial and confirm it.",
                                  },
                              ]
                            : []),
                        {
                            label: "Shared by Edge",
                            value: shared ? "Not as shipped" : "Nothing",
                            detail: central.registered
                                ? "No event, client address or log line leaves Edge. CrowdSec sends its machine name, version and rule names when it signs in."
                                : "Edge contacts nothing outside itself for this feature.",
                        },
                    ]}
                />
            </DetailSection>
            {central.registered && central.failedAt && (
                <Notice tone="warning">
                    Edge could not read the lists from CrowdSec{" "}
                    <Timestamp value={central.failedAt} />. It keeps what it read before
                    until those entries run out, and reads again every five minutes.
                </Notice>
            )}
            {shared && (
                <Notice tone="danger">
                    CrowdSec&apos;s Console options on Edge are not the ones this release
                    ships, so a sharing option may be on. Apply Edge&apos;s host files to
                    put them back.
                </Notice>
            )}
            {central.registered && !central.enrolled && (
                <Notice tone="neutral">
                    To use lists from a CrowdSec Console account, run{" "}
                    <code>sudo /usr/local/libexec/homelab-host edge-security enroll</code>{" "}
                    on the Edge console, open the link it prints while signed in to the
                    Console, accept Edge there, then refresh the connection here.
                </Notice>
            )}
            {dialog && (
                <ChangeDialog
                    {...dialogs[dialog]}
                    change={{
                        action: dialog === "disconnect" ? "disconnect" : "connect",
                    }}
                    onClose={() => setDialog(undefined)}
                >
                    {dialog === "connect" && (
                        <Notice tone="neutral">
                            What leaves Edge: a machine name and password CrowdSec makes
                            up, its version, the names of its detection rules, and
                            Edge&apos;s public address as the sender. Sharing of signals
                            is off and stays off, so no event, client address or log line
                            is sent. Nothing is refused because of a list until you select
                            it in a blocking trial and confirm it.
                        </Notice>
                    )}
                    {dialog === "disconnect" && (
                        <Notice tone="neutral">
                            The machine stays listed at CrowdSec until it is removed in
                            the Console or runs out there. Edge keeps no password for it.
                        </Notice>
                    )}
                </ChangeDialog>
            )}
        </div>
    );
}
