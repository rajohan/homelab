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
}: {
    readonly title: ReactNode;
    readonly description?: ReactNode;
    readonly icon?: LucideIcon;
    readonly actions?: ReactNode;
    /** Sorting stays beside the title, even when filters need their own row. */
    readonly order?: ReactNode;
    readonly badge?: ReactNode;
    readonly compactActions?: boolean;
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
    // Single controls share the title row down to a readable heading width.
    // Below that, give a lone button its own full-width row.
    const singleAction =
        "@max-[18rem]/section-header:has-[>button]:w-full @max-[18rem]/section-header:[&>button]:w-full";
    // A 20rem group leaves room for 10rem of title, or 18rem with status.
    // Allow the group to use its own responsive layout on a separate line.
    const compactGroupLayout = badge
        ? "@min-[39rem]/section-header:has-[[data-ui=action-group]]:w-80"
        : "@min-[31rem]/section-header:has-[[data-ui=action-group]]:w-80 @max-[31rem]/section-header:[&_[data-ui=action-group]]:grid @max-[31rem]/section-header:[&_[data-ui=action-group]]:grid-cols-1";
    const actionGroupLayout = compactActions
        ? compactGroupLayout
        : "@min-[34rem]/section-header:has-[[data-ui=action-group]]:w-80";
    const separateOrder = !!order && !!actions;
    return (
        <div className="@container/section-header min-w-0">
            <div
                className={cn(
                    "flex gap-3",
                    layout,
                    separateOrder && "[reading-flow:flex-visual]"
                )}
            >
                <div
                    className={cn(
                        "min-w-0 flex-1",
                        compactActions &&
                            !separateOrder &&
                            actions &&
                            (badge
                                ? "min-w-[min(100%,11rem)] @max-[18rem]/section-header:min-w-24"
                                : "min-w-[min(100%,7.5rem)]")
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
                                    "min-w-0 text-base leading-snug font-semibold tracking-[-0.015em] text-primary-50",
                                    Icon && badge && "-ms-8",
                                    order && "@max-[14rem]/section-header:text-sm"
                                )}
                            >
                                <HeadingLabel
                                    icon={Icon}
                                    className={
                                        order ? "@max-[14rem]/section-header:gap-1.5" : ""
                                    }
                                >
                                    {title}
                                </HeadingLabel>
                            </h2>
                            {badge}
                        </div>
                        {!separateOrder && order}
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
                            compactActions && !order && singleAction,
                            separateOrder &&
                                (badge
                                    ? "@max-3xl/section-header:order-last @max-3xl/section-header:basis-full"
                                    : "@max-[35rem]/section-header:order-last @max-[35rem]/section-header:basis-full"),
                            compactActions
                                ? "max-w-full min-w-0"
                                : "min-w-0 @min-[34rem]/section-header:shrink-0 [&>a]:w-full @min-[34rem]/section-header:[&>a]:w-auto [&>button]:w-full @min-[34rem]/section-header:[&>button]:w-auto"
                        )}
                    >
                        {actions}
                    </div>
                )}
                {separateOrder && (
                    <div className="flex w-28 max-w-[43%] min-w-0 not-has-[button]:hidden has-[[data-sorted]]:w-48 @max-[22rem]/section-header:w-11">
                        {order}
                    </div>
                )}
            </div>
        </div>
    );
}
