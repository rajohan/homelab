import { HeadingLabel, IconButton } from "@homelab/ui";
import { ChevronDown, RefreshCw, Server } from "lucide-react";
import { type ReactNode, useId } from "react";

import {
    incompleteRestart,
    reportedRestart,
    type RestartGroup,
    type RestartPlan,
    restartTargetName,
} from "./restartNavigation";
import { RestartTargetCard } from "./RestartTargetCard";

/** Group the host reboot and service rows on one named surface.
 * @param props - Filtered host group, control states and individual row actions.
 * @returns A named host section with the matching targets.
 */
export function RestartHostGroup({
    group,
    overview,
    refreshAction,
    stale,
    onRefresh,
    onRestart,
}: {
    readonly group: RestartGroup;
    readonly overview: boolean;
    readonly refreshAction: string | undefined;
    readonly stale: boolean;
    readonly onRefresh: (plan: RestartPlan) => void;
    readonly onRestart: (plan: RestartPlan) => void;
}) {
    const heading = useId();
    const first = group.plans[0];
    if (!first) return null;
    const hostCheck = group.plans.find(
        (plan) => plan.kind === "host" || plan.inspectTarget !== plan.target
    );
    const refresh = (plan: RestartPlan, name: string) => {
        const pending = refreshAction === "maintenance.inspect." + plan.inspectTarget;
        return (
            <IconButton
                label={"Refresh restart status for " + name}
                icon={RefreshCw}
                className={pending ? "[&>svg]:motion-safe:animate-spin" : undefined}
                aria-busy={pending || undefined}
                disabled={Boolean(refreshAction)}
                onClick={() => onRefresh(plan)}
            />
        );
    };
    const visible: ReactNode[] = [];
    const other: ReactNode[] = [];
    for (const plan of group.plans) {
        // Searching or filtering reveals every match without a second click.
        const fold =
            overview &&
            first.kind === "host" &&
            plan.kind === "service" &&
            !reportedRestart(plan) &&
            !incompleteRestart(plan);
        const rows = fold ? other : visible;
        rows.push(
            <RestartTargetCard
                key={plan.target}
                plan={plan}
                refresh={
                    plan.inspectTarget === hostCheck?.inspectTarget
                        ? null
                        : refresh(plan, restartTargetName(plan))
                }
                stale={stale}
                onRestart={onRestart}
            />
        );
    }
    return (
        <section
            aria-labelledby={heading}
            className="@container/restarts min-w-0 px-4 py-3 sm:px-5"
        >
            <header className="flex min-h-6 items-center gap-2">
                <h3
                    id={heading}
                    className="min-w-0 flex-1 text-sm font-semibold text-primary-50"
                >
                    <HeadingLabel icon={Server}>{group.host.label}</HeadingLabel>
                </h3>
                {hostCheck && refresh(hostCheck, group.host.label)}
            </header>
            <ul className="divide-y divide-primary-700/80 @min-[34rem]/restarts:ps-8">
                {visible}
            </ul>
            {other.length > 0 && (
                <details
                    className="group/services mt-3 scroll-my-3 overflow-clip rounded-lg border border-primary-700 bg-surface-card @min-[34rem]/restarts:ms-8"
                    onToggle={(event) => {
                        if (event.currentTarget.open)
                            event.currentTarget.scrollIntoView({
                                block: "nearest",
                                behavior: "instant",
                            });
                    }}
                >
                    <summary className="flex min-h-11 cursor-pointer list-none items-center gap-2 px-3 py-2 text-sm font-medium text-primary-100 transition-colors hover:bg-white/8 focus-visible:outline-offset-[-3px]">
                        {visible.length === 1 ? "Services" : "Other services"}
                        <span className="text-xs text-primary-400 tabular-nums">
                            {other.length}
                        </span>
                        <span className="sr-only">on {group.host.label}</span>
                        <ChevronDown
                            size={16}
                            aria-hidden="true"
                            className="ms-auto shrink-0 text-primary-400 group-open/services:rotate-180 motion-safe:transition-transform"
                        />
                    </summary>
                    <ul className="divide-y divide-primary-700 border-t border-primary-700 px-3 pb-3">
                        {other}
                    </ul>
                </details>
            )}
        </section>
    );
}
