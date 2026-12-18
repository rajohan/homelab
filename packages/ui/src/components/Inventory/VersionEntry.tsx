import { ArrowRight, Package } from "lucide-react";
import type { ReactNode } from "react";

/** Keep a package name, version comparison and available action together across widths.
 * @param props - The installed or pinned version and an optional observed target.
 * @returns One inventory row with separate external links, status and action.
 */
export function VersionEntry({
    name,
    detail,
    current,
    candidate,
    status,
    action,
    reserveAction = false,
    reason,
}: {
    readonly name: ReactNode;
    readonly detail?: ReactNode;
    readonly current: { label: string; value: string; title?: string | undefined };
    readonly candidate?:
        | { label: string; value: string; title?: string | undefined }
        | undefined;
    readonly status: ReactNode;
    readonly action?: ReactNode;
    /** Keep badges in one column when other rows have actions. */
    readonly reserveAction?: boolean;
    readonly reason?: ReactNode;
}) {
    const changed =
        candidate &&
        (current.value !== candidate.value ||
            (current.title && candidate.title && current.title !== candidate.title));
    return (
        <div
            data-ui="version-entry"
            className="relative grid min-w-0 grid-cols-[auto_minmax(0,1fr)] items-start gap-x-2.5 gap-y-2 p-3 text-sm @min-[34rem]:grid-cols-[auto_minmax(0,1fr)_auto] @min-[34rem]:items-center @min-[34rem]:gap-x-3 @min-[34rem]:px-5"
        >
            <Package
                aria-hidden="true"
                size={18}
                className="mt-0.5 shrink-0 text-accent-300 @min-[34rem]:mt-0"
            />
            <div className="grid min-w-0 gap-1 wrap-anywhere @3xl:grid-cols-[minmax(0,1fr)_minmax(0,1.25fr)] @3xl:items-center @3xl:gap-x-3">
                <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1">
                    <span className="min-w-0 font-medium text-primary-50">{name}</span>
                    {detail && <span className="text-xs text-primary-400">{detail}</span>}
                </div>
                <div className="flex flex-wrap items-start gap-x-2 gap-y-1 font-mono text-xs leading-5 tabular-nums">
                    <span
                        className="min-w-0 text-primary-300"
                        title={current.title ?? current.label}
                    >
                        <span className="sr-only">{current.label} </span>
                        {current.value}
                    </span>
                    {changed && (
                        <span
                            className="inline-flex min-w-0 items-start gap-2 text-primary-100"
                            title={candidate.title ?? candidate.label}
                        >
                            <ArrowRight
                                className="h-5 shrink-0 text-accent-300"
                                aria-hidden="true"
                                size={14}
                            />
                            <span className="sr-only">{candidate.label} </span>
                            <span className="min-w-0 rounded bg-accent-400/10 px-1.5 font-medium text-accent-200">
                                {candidate.value}
                            </span>
                        </span>
                    )}
                </div>
                {reason && (
                    <p className="col-span-full text-xs leading-5 text-primary-400">
                        {reason}
                    </p>
                )}
            </div>
            <div className="col-span-full grid min-h-11 min-w-0 grid-flow-col grid-cols-[minmax(0,1fr)] items-center gap-2 @max-[14rem]:grid-flow-row @2xs:col-span-1 @2xs:col-start-2 @min-[34rem]:col-start-3 @min-[34rem]:w-56 @min-[34rem]:justify-items-end @min-[46rem]:w-64">
                {status}
                {(action || reserveAction) && (
                    <div className="w-25 empty:hidden @max-[14rem]:w-full @3xs:w-27 @min-[34rem]:empty:block [&>button]:w-full @max-3xs:[&>button]:px-1.5">
                        {action}
                    </div>
                )}
            </div>
        </div>
    );
}
