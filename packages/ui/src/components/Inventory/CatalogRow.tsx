import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { HeadingLabel } from "../SectionHeader/HeadingLabel";

/** Keep the status, explanatory text and control on separate tracks in a capability catalogue.
 * @param props - The capability, its current state, optional feedback and the permitted controls.
 * @returns An equal-height item that stacks with its siblings when space is limited.
 */
export function CatalogRow({
    icon,
    title,
    description,
    status,
    actions,
    meta,
    feedback,
    children,
}: {
    readonly icon: LucideIcon;
    readonly title: ReactNode;
    readonly description: ReactNode;
    readonly status: ReactNode;
    readonly actions?: ReactNode;
    readonly meta?: ReactNode;
    readonly feedback?: ReactNode;
    readonly children?: ReactNode;
}) {
    return (
        <li className="@container/catalog-row flex min-w-0 flex-col rounded-xl border border-primary-700 bg-surface-card text-sm wrap-anywhere">
            <div className="flex min-w-0 flex-1 flex-col gap-3 p-4 @max-[18rem]/catalog-row:p-3">
                <div className="flex items-start justify-between gap-2 @max-[17rem]/catalog-row:flex-col [&>[data-ui=badge]]:shrink-0 [&>[data-ui=badge]]:self-start">
                    <h3 className="min-w-0 text-base font-semibold tracking-tight @max-[19rem]/catalog-row:text-sm">
                        <HeadingLabel icon={icon} className="gap-2">
                            {title}
                        </HeadingLabel>
                    </h3>
                    {status}
                </div>
                <p className="leading-relaxed text-primary-300">{description}</p>
                {children && (
                    <p className="text-xs leading-relaxed text-primary-400">{children}</p>
                )}
                {feedback && <div className="space-y-2">{feedback}</div>}
            </div>
            {(meta || actions) && (
                <div className="flex min-w-0 flex-wrap items-center justify-between gap-2 rounded-b-xl border-t border-primary-700 bg-surface-heading px-4 py-2 @max-[18rem]/catalog-row:px-3">
                    {meta && (
                        <div className="min-w-0 text-xs text-primary-400 tabular-nums">
                            {meta}
                        </div>
                    )}
                    {actions && <div className="ms-auto min-w-0">{actions}</div>}
                </div>
            )}
        </li>
    );
}
