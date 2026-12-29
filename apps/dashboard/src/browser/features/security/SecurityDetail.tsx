import { Badge, Button, DetailFacts, Inspector, Notice, Timestamp } from "@homelab/ui";
import { ShieldCheck, ShieldMinus, Unlock, X } from "lucide-react";
import { useState } from "react";

import { AskMira } from "../operator/AskMira";
import { ClientDialog } from "./ClientDialog";
import type { SecurityRow } from "./securityRows";

const actions = {
    unblock: ["Lift block", Unlock],
    drop: ["Drop kept block", X],
    exempt: ["Exempt address", ShieldCheck],
    unexempt: ["Remove exemption", ShieldMinus],
} as const;

/** Inspect one record with its operator action in the standard detail footer.
 * @param props - The selected record, whether changes are possible and the close action.
 * @returns Recorded facts and a separate confirmation for the selected address.
 */
export function SecurityDetail({
    row,
    checkedAt,
    unavailable,
    controls,
    onClose,
}: {
    readonly row: SecurityRow;
    readonly checkedAt: string;
    readonly unavailable: boolean;
    readonly controls: boolean;
    readonly onClose: () => void;
}) {
    const [confirming, setConfirming] = useState(false);
    const action = row.target && actions[row.target.action];
    return (
        <Inspector
            compactTitle={row.heading}
            title={row.title}
            icon={row.icon}
            triggerId={"security-" + row.id}
            returnTo="security"
            navigation={
                <AskMira
                    subject={{
                        kind: "security record",
                        name: row.heading,
                        host: row.router ? "monitor" : "edge",
                        service: row.router ? "homelab-unifi-threats" : "CrowdSec",
                        id: row.id,
                        at: checkedAt,
                        status: unavailable ? "Last known " + row.state : row.state,
                    }}
                />
            }
            onClose={onClose}
            titleAccessory={<Badge tone={row.tone}>{row.state}</Badge>}
            footer={
                action && (
                    <Button
                        fullWidth
                        variant="secondary"
                        icon={action[1]}
                        disabled={!controls}
                        onClick={() => setConfirming(true)}
                    >
                        {action[0]}
                    </Button>
                )
            }
        >
            <div className="space-y-4 wrap-anywhere">
                {unavailable && (
                    <Notice tone="warning">
                        Last known status · <Timestamp value={checkedAt} />
                    </Notice>
                )}
                <DetailFacts
                    layout="list"
                    items={row.facts.map((fact) => ({
                        label: fact.label,
                        value: fact.time ? (
                            <Timestamp value={fact.value} />
                        ) : (
                            <>
                                {fact.value}
                                {fact.countryCode && !row.router && (
                                    <>
                                        {" · "}
                                        <a
                                            href="https://db-ip.com/"
                                            target="_blank"
                                            rel="noreferrer"
                                            className="text-sm"
                                            title="IP geolocation by DB-IP"
                                        >
                                            DB-IP
                                        </a>
                                    </>
                                )}
                            </>
                        ),
                        ...(fact.detail ? { detail: fact.detail } : {}),
                    }))}
                />
                {row.rule && (
                    <details className="rounded-xl border border-primary-700 bg-surface-card text-sm">
                        <summary className="cursor-pointer p-3 font-medium">
                            Detection rule
                        </summary>
                        <p className="px-3 pb-3 text-primary-300">{row.rule}</p>
                    </details>
                )}
            </div>
            {confirming && (
                <ClientDialog
                    row={row}
                    disabled={!controls}
                    onClose={() => setConfirming(false)}
                />
            )}
        </Inspector>
    );
}
