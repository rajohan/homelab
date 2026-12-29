import {
    Badge,
    Button,
    DetailFacts,
    DetailSection,
    Inspector,
    Timestamp,
} from "@homelab/ui";
import { useState } from "react";

import { ClientDialog } from "./ClientDialog";
import type { SecurityRow } from "./securityRows";

const labels = {
    unblock: "Lift block…",
    drop: "Drop kept block…",
    exempt: "Exempt…",
    unexempt: "Remove exemption…",
} as const;

/** Show one record exactly as Edge reported it, with the single change an operator can make to it.
 * @param props - The selected row, whether changes are possible right now, and the close action.
 * @returns The shared detail panel with the address, source, rule and effect.
 */
export function SecurityDetail({
    row,
    controls,
    onClose,
}: {
    readonly row: SecurityRow;
    readonly controls: boolean;
    readonly onClose: () => void;
}) {
    const [confirming, setConfirming] = useState(false);
    return (
        <Inspector
            compactTitle={row.heading}
            title={row.title}
            icon={row.icon}
            onClose={onClose}
            titleAccessory={<Badge tone={row.tone}>{row.state}</Badge>}
        >
            <DetailSection
                icon={row.icon}
                title={row.heading}
                framed={false}
                actions={
                    row.action && (
                        <Button
                            size="sm"
                            variant="secondary"
                            disabled={!controls}
                            onClick={() => setConfirming(true)}
                        >
                            {labels[row.action]}
                        </Button>
                    )
                }
            >
                <DetailFacts
                    layout="row"
                    items={row.facts.map((fact) => ({
                        label: fact.label,
                        value: fact.time ? <Timestamp value={fact.value} /> : fact.value,
                        ...(fact.detail ? { detail: fact.detail } : {}),
                    }))}
                />
            </DetailSection>
            {confirming && (
                <ClientDialog row={row} onClose={() => setConfirming(false)} />
            )}
        </Inspector>
    );
}
