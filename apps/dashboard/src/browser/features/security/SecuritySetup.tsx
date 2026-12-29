import type { SecurityStatus } from "@homelab/contracts/security";
import { Button, DetailSection } from "@homelab/ui";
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
    const passed = setup.steps.filter((step) => step.done);
    // The setup needs the release's files first, and refuses without them.
    const runnable =
        open.some((step) => step.action === "setup") &&
        open.every((step) => step.key !== "files");
    return (
        <div className="border-b border-primary-700 p-4 sm:p-5">
            <DetailSection
                icon={ListChecks}
                title="Setup"
                count={open.length}
                actions={
                    <Button
                        size="sm"
                        icon={Wrench}
                        disabled={!controls || !runnable}
                        onClick={() => setConfirming(true)}
                    >
                        Run setup
                    </Button>
                }
            >
                <ul className="space-y-3 text-sm">
                    {open.map((step) => (
                        <li key={step.key} className="flex gap-2">
                            <CircleDashed
                                size={16}
                                aria-hidden="true"
                                className="mt-0.5 flex-none text-amber-300"
                            />
                            <span className="min-w-0 wrap-anywhere text-primary-200">
                                {step.detail || step.label} <SetupProvider step={step} />
                            </span>
                        </li>
                    ))}
                </ul>
                {passed.length > 0 && (
                    <details className="text-sm">
                        <summary className="cursor-pointer text-primary-300">
                            {passed.length === 1
                                ? "1 check passed"
                                : passed.length + " checks passed"}
                        </summary>
                        <ul className="mt-2 space-y-2">
                            {passed.map((step) => (
                                <li key={step.key} className="flex gap-2">
                                    <CircleCheck
                                        size={16}
                                        aria-hidden="true"
                                        className="mt-0.5 flex-none text-emerald-300"
                                    />
                                    {step.label}
                                </li>
                            ))}
                        </ul>
                    </details>
                )}
            </DetailSection>

            {confirming && (
                <ChangeDialog
                    disabled={!controls || !runnable}
                    title="Set up detection on Edge?"
                    description="Install missing CrowdSec tools and start detection and safety timers. Edge stays in Observe."
                    confirmLabel="Run setup"
                    change={{ action: "setup" }}
                    onClose={() => setConfirming(false)}
                />
            )}
        </div>
    );
}
