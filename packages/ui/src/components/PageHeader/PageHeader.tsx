import { type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "../../lib/classNames";
import { HeadingLabel } from "../SectionHeader/HeadingLabel";

/**
 * Render a page heading with optional introductory text, status and an eyebrow label.
 * @returns The component's rendered content for its current state.
 */
export function PageHeader({
    title,
    icon,
    description,
    eyebrow,
    accessory,
    actions,
}: {
    title: string;
    icon?: LucideIcon;
    description?: ReactNode;
    eyebrow?: string;
    accessory?: ReactNode;
    actions?: ReactNode;
}) {
    return (
        <header className="@container/page-header mb-3">
            <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
                <div className="min-w-0">
                    {eyebrow && (
                        <p className="text-xs font-semibold tracking-widest text-primary-400 uppercase">
                            {eyebrow}
                        </p>
                    )}
                    <div
                        className={cn(
                            "my-2 flex flex-wrap items-center gap-x-3 gap-y-2",
                            icon && accessory && "ps-[calc(25px+var(--spacing)*2.5)]"
                        )}
                    >
                        <h1
                            className={cn(
                                "min-w-0 text-3xl leading-tight font-semibold tracking-tight sm:text-4xl",
                                icon &&
                                    accessory &&
                                    "-ms-[calc(25px+var(--spacing)*2.5)]",
                                accessory && "@max-[20rem]/page-header:text-2xl"
                            )}
                        >
                            <HeadingLabel icon={icon} size={25} className="gap-2.5">
                                {title}
                            </HeadingLabel>
                        </h1>
                        {accessory && (
                            <div className="flex shrink-0 items-center">{accessory}</div>
                        )}
                    </div>
                    {description && (
                        <p
                            className={cn(
                                "max-w-3xl text-sm leading-6 text-primary-400",
                                icon && "ps-[calc(25px+var(--spacing)*2.5)]"
                            )}
                        >
                            {description}
                        </p>
                    )}
                </div>
                {actions && (
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                        {actions}
                    </div>
                )}
            </div>
        </header>
    );
}
