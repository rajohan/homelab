import type { SecurityStatus } from "@homelab/contracts/security";
import { Button, DetailSection, Notice } from "@homelab/ui";
import { CircleCheck, CircleDashed, ListChecks, Wrench } from "lucide-react";
import { useState } from "react";

import { ChangeDialog } from "./ChangeDialog";
import { SetupProvider } from "./SetupProvider";

/** Show what detection on Edge still needs, and run the one action that provides most of it.
 * @param props - The setup steps Edge reported and whether a change can be sent right now.
 * @returns A checklist where every open step names who closes it.
 */
export function SecuritySetup({
    setup,
    controls,
}: {
    readonly setup: SecurityStatus["setup"];
    readonly controls: boolean;
}) {
    const [confirming, setConfirming] = useState(false);
    const open = setup.steps.filter((step) => !step.done);
    // The setup needs the release's files first, and refuses without them.
    const runnable =
        open.some((step) => step.action === "setup") &&
        open.every((step) => step.key !== "files");
    return (
        <div className="space-y-3 px-4 pb-4 sm:px-5 sm:pb-5">
            <DetailSection
                icon={ListChecks}
                title="Setup on Edge"
                count={open.length}
                actions={
                    <Button
                        size="sm"
                        icon={Wrench}
                        disabled={!controls || !runnable}
                        onClick={() => setConfirming(true)}
                    >
                        Run setup…
                    </Button>
                }
            >
                <ul className="space-y-2 text-sm">
                    {setup.steps.map((step) => (
                        <li key={step.key} className="flex gap-2">
                            {step.done ? (
                                <CircleCheck
                                    size={16}
                                    aria-hidden="true"
                                    className="mt-0.5 flex-none text-emerald-300"
                                />
                            ) : (
                                <CircleDashed
                                    size={16}
                                    aria-hidden="true"
                                    className="mt-0.5 flex-none text-amber-300"
                                />
                            )}
                            <span className="min-w-0">
                                <span className="font-medium text-primary-100">
                                    {step.label}
                                </span>
                                <span className="sr-only">
                                    {step.done ? " (done)" : " (open)"}
                                </span>
                                {!step.done && (
                                    <span className="block text-xs wrap-anywhere text-primary-300">
                                        {step.detail} <SetupProvider step={step} />
                                    </span>
                                )}
                            </span>
                        </li>
                    ))}
                </ul>
            </DetailSection>
            <Notice tone="neutral">
                Edge stays in Observe until this list is done and a blocking trial is
                confirmed. Nothing is refused for this feature meanwhile.
            </Notice>
            {confirming && (
                <ChangeDialog
                    title="Set up detection on Edge?"
                    description="Edge installs CrowdSec and its command line tool if they are missing, has systemd read this release's units, and starts detection with its two timers. Edge stays in Observe, so nothing is refused. Running the setup again is safe."
                    confirmLabel="Run setup"
                    change={{ action: "setup" }}
                    onClose={() => setConfirming(false)}
                >
                    <Notice tone="neutral">
                        A missing program is downloaded from CrowdSec&apos;s releases on
                        GitHub and checked against its published digest. This can take a
                        few minutes.
                    </Notice>
                </ChangeDialog>
            )}
        </div>
    );
}
