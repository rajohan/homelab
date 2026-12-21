import type { LucideIcon } from "lucide-react";
import type { ReactNode, Ref } from "react";

import { SectionHeader } from "../SectionHeader/SectionHeader";

/** Keep sorting beside the heading, moving the search field to its own row only when necessary.
 * @param props - Section identity, optional count or freshness, and the list controls.
 * @returns A responsive toolbar inside the list's single scroll surface.
 */
export function InventoryToolbar({
    ref,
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
    readonly ref?: Ref<HTMLDivElement>;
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
    // Reserve room for the title, action group and sort controls before
    // bringing a full-width search field into the heading row.
    function fieldLayout() {
        if (filter && search)
            return "order-last grid w-full min-w-0 gap-2 @min-[31rem]/inventory-tools:grid-cols-[minmax(0,1fr)_minmax(0,1fr)] @min-[55rem]/inventory-tools:order-0 @min-[55rem]/inventory-tools:w-124";
        if (filter)
            return "order-last w-full @min-[30rem]/inventory-tools:order-0 @min-[30rem]/inventory-tools:w-56 @min-[38rem]/inventory-tools:w-64";
        if (actions)
            return "order-last w-full @min-[64rem]/inventory-tools:order-0 @min-[64rem]/inventory-tools:w-60";
        if (primary)
            return "order-last w-full @min-[47rem]/inventory-tools:order-0 @min-[47rem]/inventory-tools:w-60";
        return "order-last w-full @min-[28rem]/inventory-tools:order-0 @min-[28rem]/inventory-tools:w-48 @min-[40rem]/inventory-tools:w-60";
    }
    return (
        <div
            ref={ref}
            className="inventory-tools @container/inventory-tools space-y-3 border-y border-primary-700 px-4 py-3 first:border-t-0 sm:px-5"
        >
            <div className="flex flex-wrap items-center gap-x-2 gap-y-3 [reading-flow:flex-visual] @max-[34rem]/inventory-tools:items-start @max-[20rem]/inventory-tools:gap-x-1 [&>button]:min-h-form-control">
                {/* Size the title from the space left by its actual controls. */}
                <div className="min-w-0 flex-1 @max-[34rem]/inventory-tools:[&_h2]:flex @max-[34rem]/inventory-tools:[&_h2]:min-h-11 @max-[34rem]/inventory-tools:[&_h2]:items-center @max-[12rem]/section-header:[&_h2]:text-sm @max-[10rem]/section-header:[&_h2_svg]:hidden">
                    <SectionHeader icon={icon} title={title} badge={badge} />
                </div>
                {(filter || search) && (
                    <div className={fieldLayout()}>
                        {filter}
                        {search}
                    </div>
                )}
                {actions && (
                    <div className="order-last w-full min-w-0 *:w-full @min-[22rem]/inventory-tools:not-has-[[data-ui=action-group]]:order-0 @min-[22rem]/inventory-tools:not-has-[[data-ui=action-group]]:w-auto @min-[47rem]/inventory-tools:order-0 @min-[47rem]/inventory-tools:has-[[data-ui=action-group]]:w-82 [&>button]:min-h-form-control">
                        {actions}
                    </div>
                )}
                {order && (
                    <div className="flex w-23 items-center @max-[35rem]/inventory-tools:not-has-[[data-sorted]]:w-11 @min-[35rem]/inventory-tools:w-46 @min-[35rem]/inventory-tools:[&_fieldset>button:first-child]:flex-1">
                        {order}
                    </div>
                )}
                {primary}
            </div>
            {children}
        </div>
    );
}
