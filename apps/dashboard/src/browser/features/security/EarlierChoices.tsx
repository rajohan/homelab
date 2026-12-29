import type { SecurityOverview } from "@homelab/contracts/security";
import { ActionGroup, Button, Notice, Timestamp } from "@homelab/ui";
import { RotateCcw, X } from "lucide-react";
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
                Edge was reinstalled. {count} saved{" "}
                {count === 1 ? "exemption" : "exemptions"} from{" "}
                <Timestamp value={kept.keptAt} />.
            </p>
            <ActionGroup className="mt-3">
                <Button
                    size="sm"
                    variant="secondary"
                    disabled={!controls}
                    icon={RotateCcw}
                    onClick={() => setRestoring(true)}
                >
                    Restore
                </Button>
                <Button
                    size="sm"
                    variant="secondary"
                    disabled={!controls}
                    icon={X}
                    onClick={() => setRestoring(false)}
                >
                    Discard
                </Button>
            </ActionGroup>
            {restoring !== undefined && (
                <ChangeDialog
                    disabled={!controls}
                    title={
                        restoring
                            ? "Restore the earlier exemptions?"
                            : "Discard saved exemptions?"
                    }
                    description={
                        restoring
                            ? "Restore unexpired exemptions only. This can lift existing blocks. The mode stays unchanged."
                            : "Discard only the previous installation’s exemptions."
                    }
                    confirmLabel={restoring ? "Restore exemptions" : "Discard"}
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
                                    · {row.reason} ·{" "}
                                    {row.until ? (
                                        <Timestamp value={row.until} />
                                    ) : (
                                        "Until removed"
                                    )}
                                </li>
                            ))}
                        </ul>
                    )}
                </ChangeDialog>
            )}
        </Notice>
    );
}
