import { ChevronDown, GitFork } from "lucide-react";
import { useState } from "react";

import { ResourceImpact } from "./ResourceImpact";
import type { RestartPlan } from "./restartNavigation";

/** Fetch dependencies only for expanded targets, including manual-only units and batch members.
 * @param props - Versioned plan from the displayed list or confirmation.
 * @returns A compact toggle and lazily mounted impact section. */
export function RestartImpact({
    plan,
    readOnly = false,
}: {
    readonly plan: RestartPlan;
    readonly readOnly?: boolean;
}) {
    const [open, setOpen] = useState(false);
    return (
        <div>
            <button
                type="button"
                className="flex min-h-9 items-center gap-2 text-sm font-medium text-primary-300 transition-colors hover:text-primary-100"
                aria-label={`Dependencies for ${plan.label}`}
                aria-expanded={open}
                onClick={() => setOpen(!open)}
            >
                <GitFork size={15} aria-hidden="true" />
                Dependencies
                <ChevronDown
                    size={14}
                    className={open ? "rotate-180" : ""}
                    aria-hidden="true"
                />
            </button>
            {open && (
                <div className="mt-1 rounded-lg border border-primary-700 bg-surface-card p-3">
                    <ResourceImpact
                        target={{
                            kind: "restart",
                            id: plan.target,
                            revision: plan.revision,
                        }}
                        readOnly={readOnly}
                    />
                </div>
            )}
        </div>
    );
}
