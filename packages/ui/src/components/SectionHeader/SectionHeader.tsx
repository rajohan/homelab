import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "../../lib/classNames";
import { HeadingLabel } from "./HeadingLabel";

/**
 * Display a section title, supporting text, icon and optional actions.
 * @returns The component's rendered content for its current state.
 */
export function SectionHeader({
    title,
    description,
    icon: Icon,
    actions,
    order,
    badge,
    compactActions = false,
    centerWhenStacked = false,
}: {
    readonly title: ReactNode;
    readonly description?: string;
    readonly icon?: LucideIcon;
    readonly actions?: ReactNode;
    /** Sorting stays beside the title, even when filters need their own row. */
    readonly order?: ReactNode;
    readonly badge?: ReactNode;
    readonly compactActions?: boolean;
    readonly centerWhenStacked?: boolean;
}) {
    // Center a single row. Keep actions at the title when supporting text wraps.
    const layout = compactActions
        ? cn(
              "flex-row flex-wrap justify-between",
              description ? "items-start" : "items-center"
          )
        : cn(
              "flex-col @min-[34rem]/section-header:flex-row @min-[34rem]/section-header:justify-between",
              description
                  ? "@min-[34rem]/section-header:items-start"
                  : "@min-[34rem]/section-header:items-center"
          );
    // A 20rem group leaves room for 10rem of title, or 18rem with status.
    // Allow the group to use its own responsive layout on a separate line.
    const compactGroupLayout = badge
        ? "@min-[39rem]/section-header:has-[[data-ui=action-group]]:w-80"
        : "@min-[31rem]/section-header:has-[[data-ui=action-group]]:w-80 @max-[31rem]/section-header:[&_[data-ui=action-group]]:grid @max-[31rem]/section-header:[&_[data-ui=action-group]]:grid-cols-1";
    const actionGroupLayout = compactActions
        ? compactGroupLayout
        : "@min-[34rem]/section-header:has-[[data-ui=action-group]]:w-80";
    return (
        <div className="@container/section-header min-w-0">
            <div
                className={cn(
                    "flex gap-3",
                    centerWhenStacked
                        ? "flex-col items-center @min-[24rem]/section-header:flex-row @min-[24rem]/section-header:justify-between"
                        : layout
                )}
            >
                <div
                    className={cn(
                        "min-w-0 flex-1",
                        order &&
                            actions &&
                            (badge
                                ? "@max-3xl/section-header:basis-full"
                                : "@max-[35rem]/section-header:basis-full"),
                        compactActions &&
                            actions &&
                            !centerWhenStacked &&
                            (badge
                                ? "min-w-[min(100%,14rem)]"
                                : "min-w-[min(100%,10rem)]")
                    )}
                >
                    <div className="flex min-w-0 items-center justify-between gap-2">
                        <div
                            className={cn(
                                "flex min-w-0 flex-wrap items-center gap-2",
                                Icon && badge && "ps-8"
                            )}
                        >
                            <h2
                                className={cn(
                                    "min-w-0 text-xl leading-snug font-semibold tracking-tight text-primary-50",
                                    Icon && badge && "-ms-8",
                                    badge && "@max-[17rem]/section-header:text-lg"
                                )}
                            >
                                <HeadingLabel icon={Icon}>{title}</HeadingLabel>
                            </h2>
                            {badge}
                        </div>
                        {order}
                    </div>
                    {description && (
                        <p
                            className={cn(
                                "mt-1 max-w-2xl text-sm leading-6 wrap-anywhere text-primary-400",
                                Icon && "ps-8"
                            )}
                        >
                            {description}
                        </p>
                    )}
                </div>
                {actions && (
                    <div
                        className={cn(
                            "has-[[data-ui=action-group]]:w-full",
                            actionGroupLayout,
                            order && !badge && "@max-[35rem]/section-header:w-full",
                            compactActions
                                ? "max-w-full min-w-0"
                                : "min-w-0 @min-[34rem]/section-header:shrink-0 [&>a]:w-full @min-[34rem]/section-header:[&>a]:w-auto [&>button]:w-full @min-[34rem]/section-header:[&>button]:w-auto"
                        )}
                    >
                        {actions}
                    </div>
                )}
            </div>
        </div>
    );
}
