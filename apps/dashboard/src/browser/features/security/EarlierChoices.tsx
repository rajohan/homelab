import type { SecurityOverview } from "@homelab/contracts/security";
import { ActionGroup, Button, Notice, Timestamp } from "@homelab/ui";
import { useState } from "react";

import { ChangeDialog } from "./ChangeDialog";

/** Offer the exemptions the dashboard kept from the Edge that was set up before this one.
 * @param props - What was kept, and whether a change can be sent right now.
 * @returns A notice with the two choices: hand them to this Edge, or start without them.
 */
export function EarlierChoices({
    kept,
    controls,
}: {
    readonly kept: NonNullable<SecurityOverview["kept"]>;
    readonly controls: boolean;
}) {
    const [restoring, setRestoring] = useState<boolean>();
    const count = kept.exemptions.length;
    return (
        <Notice tone="neutral">
            <p>
                <strong className="font-semibold">Edge was set up again.</strong> The
                dashboard kept {count} {count === 1 ? "exemption" : "exemptions"} of the
                earlier installation, last seen <Timestamp value={kept.keptAt} />. This
                installation started in Observe with none of them. No block and no mode is
                ever restored.
            </p>
            <ActionGroup stretch={false}>
                <Button
                    size="sm"
                    variant="secondary"
                    disabled={!controls}
                    onClick={() => setRestoring(true)}
                >
                    Restore exemptions…
                </Button>
                <Button
                    size="sm"
                    variant="secondary"
                    disabled={!controls}
                    onClick={() => setRestoring(false)}
                >
                    Start without them…
                </Button>
            </ActionGroup>
            {restoring !== undefined && (
                <ChangeDialog
                    title={
                        restoring
                            ? "Restore the earlier exemptions?"
                            : "Start without the earlier exemptions?"
                    }
                    description={
                        restoring
                            ? "Edge takes over the kept exemptions that have not run out. An exempt address is still detected but not blocked. Edge stays in the mode it is in, and blocking still needs a new trial that you confirm."
                            : "The dashboard forgets the exemptions it kept from the earlier installation. This Edge keeps the ones it has."
                    }
                    confirmLabel={restoring ? "Restore exemptions" : "Start without them"}
                    change={{ action: "restore", exemptions: restoring }}
                    onClose={() => setRestoring(undefined)}
                >
                    {restoring && (
                        <ul className="space-y-1 text-sm">
                            {kept.exemptions.map((row) => (
                                <li key={row.client} className="wrap-anywhere">
                                    <span className="font-medium text-primary-100">
                                        {row.client}
                                    </span>{" "}
                                    · {row.reason}
                                </li>
                            ))}
                        </ul>
                    )}
                </ChangeDialog>
            )}
        </Notice>
    );
}
