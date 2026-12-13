import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "../../lib/classNames";
import { HeadingLabel } from "../SectionHeader/HeadingLabel";

/** Present one named item in a settings or operations list with its status and independent actions.
 * @returns A responsive list entry whose controls wrap beneath the description on narrow screens.
 */
export function CatalogRow({
    icon,
    title,
    description,
    status,
    menu,
    actions,
    meta,
    feedback,
    children,
}: {
    readonly icon?: LucideIcon;
    /** A compact menu that stays with the name when actions move below. */
    readonly menu?: ReactNode;
    readonly title: ReactNode;
    readonly description?: ReactNode;
    readonly status?: ReactNode;
    readonly actions?: ReactNode;
    readonly meta?: ReactNode;
    /** Keep action feedback below all columns so messages never resize the controls. */
    readonly feedback?: ReactNode;
    readonly children?: ReactNode;
}) {
    return (
        <li className="@container/catalog-row min-w-0 py-3 first:pt-0 last:pb-0">
            <div className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-start gap-y-3 @min-[36rem]/catalog-row:grid-cols-[minmax(0,1fr)_auto_auto]">
                <div className="min-w-0">
                    <div
                        className={cn(
                            "flex flex-wrap items-center gap-x-2 gap-y-1",
                            icon && "ps-8"
                        )}
                    >
                        <h3
                            className={cn(
                                "min-w-0 text-base font-semibold tracking-tight",
                                icon && "-ms-8"
                            )}
                        >
                            <HeadingLabel icon={icon}>{title}</HeadingLabel>
                        </h3>
                        {meta && (
                            <span className="text-xs text-primary-400 tabular-nums">
                                {meta}
                            </span>
                        )}
                        {status}
                    </div>
                    {description && (
                        <div
                            className={cn(
                                "mt-1 text-sm leading-snug wrap-anywhere text-primary-400",
                                icon && "ps-8"
                            )}
                        >
                            {description}
                        </div>
                    )}
                </div>
                {menu && (
                    <div className="col-start-2 row-start-1 -my-2 ms-2 -me-2 @min-[36rem]/catalog-row:col-start-3 @min-[36rem]/catalog-row:my-0">
                        {menu}
                    </div>
                )}
                {actions && (
                    <div
                        className={cn(
                            "col-span-full flex min-w-0 flex-wrap items-center gap-2 @min-[36rem]/catalog-row:col-span-1 @min-[36rem]/catalog-row:col-start-2 @min-[36rem]/catalog-row:row-start-1 @min-[36rem]/catalog-row:ms-3",
                            icon && "ps-8 @min-[36rem]/catalog-row:ps-0",
                            menu && "@max-[36rem]/catalog-row:[&>button]:flex-1"
                        )}
                    >
                        {actions}
                    </div>
                )}
                {feedback && (
                    <div className="col-span-full min-w-0 space-y-2">{feedback}</div>
                )}
                {children && (
                    <div
                        className={cn(
                            "col-span-full min-w-0 space-y-1 text-sm text-primary-300 empty:hidden",
                            icon && "ps-8"
                        )}
                    >
                        {children}
                    </div>
                )}
            </div>
        </li>
    );
}
