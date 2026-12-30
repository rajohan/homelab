import { Badge, Button, DetailFacts, Inspector, Notice, Timestamp } from "@homelab/ui";
import { ShieldCheck, ShieldMinus, Unlock, X } from "lucide-react";
import { useState } from "react";

import { AskMira } from "../operator/AskMira";
import { ClientDialog } from "./ClientDialog";
import { ClientText } from "./ClientText";
import "./country-flag.css";
import type { SecurityFact, SecurityRow } from "./securityRows";

function renderFact(fact: SecurityFact, router = false) {
    if (fact.time) return <Timestamp value={fact.value} />;
    if (fact.address) return <ClientText text={fact.value} />;
    if (!fact.countryCode) return fact.value;

    // Map the two validated letters to regional indicators, starting at U+1F1E6 for A.
    const offset = 0x1_f1_e6 - "A".codePointAt(0)!;
    const pair = Array.from(
        fact.countryCode,
        (letter) => offset + letter.codePointAt(0)!
    );
    return (
        <span className="flex items-start gap-1.5">
            <span
                className="w-5 flex-none font-['Homelab_flags'] text-lg/5 font-normal"
                aria-hidden="true"
            >
                {String.fromCodePoint(...pair)}
            </span>
            <span>
                {fact.value}
                {!router && (
                    <>
                        {" · "}
                        <a
                            href="https://db-ip.com/"
                            target="_blank"
                            rel="noreferrer"
                            className="text-sm whitespace-nowrap"
                            title="IP geolocation by DB-IP"
                        >
                            DB-IP
                        </a>
                    </>
                )}
            </span>
        </span>
    );
}

const actions = {
    unblock: ["Lift block", Unlock],
    drop: ["Drop kept block", X],
    exempt: ["Exempt address", ShieldCheck],
    unexempt: ["Remove exemption", ShieldMinus],
} as const;

/** Inspect one record with its operator action in the standard detail footer.
 * @param props - The selected record, its return focus target, whether changes are possible and the close action.
 * @returns Recorded facts and a separate confirmation for the selected address.
 */
export function SecurityDetail({
    triggerId,
    row,
    checkedAt,
    unavailable,
    controls,
    onClose,
}: {
    readonly triggerId: string;
    readonly row: SecurityRow;
    readonly checkedAt: string;
    readonly unavailable: boolean;
    readonly controls: boolean;
    readonly onClose: () => void;
}) {
    const [confirming, setConfirming] = useState(false);
    const action = row.target && actions[row.target.action];
    const edgeService = row.request ? "traefik-edge" : "CrowdSec";
    return (
        <Inspector
            compactTitle={row.router ? "UniFi" : row.heading}
            title={row.title}
            icon={row.icon}
            triggerId={triggerId}
            returnTo="security"
            navigation={
                <AskMira
                    subject={{
                        kind: "security record",
                        name: row.request ? row.title : row.heading,
                        host: row.router ? "monitor" : "edge",
                        service: row.router ? "homelab-unifi-threats" : edgeService,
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
                        value: renderFact(fact, row.router),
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
