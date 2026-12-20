import { ChevronDown, GitFork } from "lucide-react";
import { type ReactNode, useLayoutEffect, useRef, useState } from "react";

import { ResourceImpact } from "./ResourceImpact";
import { type RestartPlan, restartTargetName } from "./restartNavigation";

/** Fetch dependencies only for expanded targets, including external units and batch members.
 * @param props - Versioned plan, freshness, confirmation mode and adjacent row actions.
 * @returns A compact toggle and lazily mounted impact section. */
export function RestartImpact({
    plan,
    readOnly = false,
    stale = false,
    children,
}: {
    readonly plan: RestartPlan;
    readonly readOnly?: boolean;
    readonly stale?: boolean;
    readonly children?: ReactNode;
}) {
    const [open, setOpen] = useState(false);
    const panel = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        if (open)
            panel.current?.scrollIntoView({ block: "nearest", behavior: "instant" });
    }, [open]);
    return (
        <>
            <div className="flex min-w-0 flex-wrap items-center gap-2 empty:hidden @min-[39rem]/restarts:gap-4">
                {!stale && (
                    <button
                        type="button"
                        className="group/impact flex min-h-11 cursor-pointer items-center gap-1.5 rounded-md text-sm font-medium text-primary-300 transition-colors hover:text-primary-50 focus-visible:outline-2 focus-visible:outline-accent-300"
                        aria-label={`Dependencies for ${restartTargetName(plan)}`}
                        aria-expanded={open}
                        onClick={() => setOpen(!open)}
                    >
                        <GitFork
                            size={15}
                            className="@max-[16rem]/target:hidden"
                            aria-hidden="true"
                        />
                        Dependencies
                        <ChevronDown
                            size={14}
                            className="group-aria-expanded/impact:rotate-180 motion-safe:transition-transform"
                            aria-hidden="true"
                        />
                    </button>
                )}
                {children && (
                    <div className="ms-auto flex items-center gap-2 empty:hidden">
                        {children}
                    </div>
                )}
            </div>
            {open && !stale && (
                <div
                    ref={panel}
                    className="col-span-full min-w-0 scroll-mt-14 rounded-lg border border-primary-700 bg-surface-card p-3"
                >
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
        </>
    );
}
