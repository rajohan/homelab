import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { SectionHeader } from "../SectionHeader/SectionHeader";

/** Keep sorting beside the heading, moving the search field to its own row only when necessary.
 * @param props - Section identity, optional count or freshness, and the list controls.
 * @returns A responsive toolbar inside the list's single scroll surface.
 */
export function InventoryToolbar({
    title,
    icon,
    badge,
    order,
    actions,
    primary,
    search,
    filter,
    children,
}: {
    readonly title: string;
    readonly icon: LucideIcon;
    readonly badge?: ReactNode;
    readonly actions?: ReactNode;
    /** A single labelled action that collapses to its icon beside sorting on narrow screens. */
    readonly primary?: ReactNode;
    readonly order?: ReactNode;
    readonly filter?: ReactNode;
    readonly search?: ReactNode;
    readonly children?: ReactNode;
}) {
    return (
        <div className="inventory-tools @container/inventory-tools space-y-3 border-y border-primary-700 px-4 py-3 first:border-t-0 sm:px-5">
            <div
                data-primary={primary ? "" : undefined}
                className="flex flex-wrap items-center gap-x-2 gap-y-3 [reading-flow:flex-visual] @max-[34rem]/inventory-tools:items-start @max-[17rem]/inventory-tools:data-primary:gap-x-1 @max-[14rem]/inventory-tools:gap-x-1 @max-[17rem]/inventory-tools:data-primary:has-[[data-sorted]]:[&_h2]:text-sm @max-[17rem]/inventory-tools:data-primary:has-[[data-sorted]]:[&_h2_svg]:hidden"
            >
                <div className="min-w-0 flex-1 @max-[34rem]/inventory-tools:[&_h2]:flex @max-[34rem]/inventory-tools:[&_h2]:min-h-11 @max-[34rem]/inventory-tools:[&_h2]:items-center @max-[14rem]/inventory-tools:[&_h2]:text-sm @max-[14rem]/inventory-tools:[&_h2_svg]:hidden">
                    <SectionHeader icon={icon} title={title} badge={badge} />
                </div>
                {filter ? (
                    <div
                        className={
                            search
                                ? "order-last grid w-full min-w-0 gap-2 @min-[31rem]/inventory-tools:grid-cols-[minmax(0,1fr)_minmax(0,1fr)] @min-[55rem]/inventory-tools:order-0 @min-[55rem]/inventory-tools:w-124"
                                : "order-last w-full @min-[30rem]/inventory-tools:order-0 @min-[30rem]/inventory-tools:w-64"
                        }
                    >
                        {filter}
                        {search}
                    </div>
                ) : (
                    search && (
                        <div
                            className={
                                primary
                                    ? "order-last w-full @min-[47rem]/inventory-tools:order-0 @min-[47rem]/inventory-tools:w-60"
                                    : "order-last w-full @min-[28rem]/inventory-tools:order-0 @min-[28rem]/inventory-tools:w-48 @min-[40rem]/inventory-tools:w-60"
                            }
                        >
                            {search}
                        </div>
                    )
                )}
                {actions && (
                    <div className="order-last w-full min-w-0 *:w-full @min-[22rem]/inventory-tools:not-has-[[data-ui=action-group]]:order-0 @min-[22rem]/inventory-tools:not-has-[[data-ui=action-group]]:w-auto @min-[47rem]/inventory-tools:order-0 @min-[47rem]/inventory-tools:has-[[data-ui=action-group]]:w-82">
                        {actions}
                    </div>
                )}
                {order && (
                    <div className="flex w-23 items-center @max-[34rem]/inventory-tools:min-h-11 @max-[22rem]/inventory-tools:not-has-[[data-sorted]]:w-11 @min-[35rem]/inventory-tools:w-46 @min-[35rem]/inventory-tools:[&_fieldset>button:first-child]:flex-1">
                        {order}
                    </div>
                )}
                {primary}
            </div>
            {children}
        </div>
    );
}
