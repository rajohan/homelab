import { HeadingLabel, IconButton } from "@homelab/ui";
import { RefreshCw, Server } from "lucide-react";
import { useId } from "react";

import {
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
    refreshAction,
    stale,
    onRefresh,
    onRestart,
}: {
    readonly group: RestartGroup;
    readonly refreshAction: string | undefined;
    readonly stale: boolean;
    readonly onRefresh: (plan: RestartPlan) => void;
    readonly onRestart: (plan: RestartPlan) => void;
}) {
    const heading = useId();
    const first = group.plans[0];
    if (!first) return null;
    const shared =
        group.plans.length > 1 &&
        group.plans.every((plan) => plan.inspectTarget === first.inspectTarget);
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
                {shared && refresh(first, group.host.label)}
            </header>
            <ul className="divide-y divide-primary-700/80 @min-[34rem]/restarts:ps-8">
                {group.plans.map((plan) => (
                    <RestartTargetCard
                        key={plan.target}
                        plan={plan}
                        refresh={shared ? null : refresh(plan, restartTargetName(plan))}
                        stale={stale}
                        onRestart={onRestart}
                    />
                ))}
            </ul>
        </section>
    );
}
