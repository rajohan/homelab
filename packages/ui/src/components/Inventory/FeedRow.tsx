import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";

import { OpenArrow } from "./OpenArrow";

/** Keep navigation and detail rows aligned even when the description wraps.
 * @param props - Leading symbol, row content and the link or button that opens the item.
 * @returns A full-width link or button with shared focus and hover feedback.
 */
export function FeedRow({
    icon,
    status,
    detail,
    accessory,
    disclosure = false,
    render,
    children,
}: {
    readonly icon: ReactNode;
    readonly status?: ReactNode;
    readonly detail?: ReactNode;
    /** An independent action, such as Stop, outside the row's own button. */
    readonly accessory?: ReactNode;
    /** A native summary reveals content in place instead of opening a separate view. */
    readonly disclosure?: boolean;
    readonly render: (props: { className: string; children: ReactNode }) => ReactNode;
    readonly children: ReactNode;
}) {
    const content = (
        <>
            <span className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)_auto] items-start gap-x-2 wrap-anywhere [--indent:calc(1.25rem+var(--feed-gap))]">
                {/* Center the title group on compact rows, keeping its icon on the first line. */}
                <span
                    className={`col-start-1 row-start-1 grid min-w-0 grid-cols-[var(--indent)_minmax(0,1fr)] content-center items-start ${detail ? "" : "@min-[24rem]/row:min-h-10"} ${accessory ? "@max-[24rem]/row:min-h-11 @max-[14rem]/row:col-span-full" : ""}`}
                >
                    <span
                        aria-hidden="true"
                        className="grid h-lh w-5 place-items-center [&>svg]:size-4.5"
                    >
                        {icon}
                    </span>
                    {children}
                </span>
                {status && (
                    <span
                        className={`col-start-2 row-start-1 flex min-h-5 max-w-40 min-w-0 items-center justify-end text-right @max-[14rem]/row:col-span-full @max-[14rem]/row:row-start-3 @max-[14rem]/row:mt-1 @max-[14rem]/row:justify-start @min-[24rem]/row:row-span-2 ${accessory ? "@min-[14rem]/row:min-h-11" : "@max-[14rem]/row:ms-(--indent) @min-[24rem]/row:min-h-10"}`}
                    >
                        {status}
                    </span>
                )}
                {detail && (
                    <span
                        className={`col-span-full row-start-2 min-w-0 @min-[24rem]/row:col-span-1 @min-[24rem]/row:col-start-1 ${accessory ? "@min-[14rem]/row:ms-(--indent)" : "ms-(--indent)"}`}
                    >
                        {detail}
                    </span>
                )}
            </span>
            {disclosure ? (
                <ChevronRight
                    size={16}
                    aria-hidden="true"
                    className="h-10 shrink-0 text-primary-400 group-open:rotate-90 motion-safe:transition-transform"
                />
            ) : (
                <OpenArrow
                    className={`text-primary-400 group-hover:text-accent-300 group-focus-visible:text-accent-300 ${accessory ? "top-2.5 h-11" : "h-10 @max-[24rem]/row:h-5"}`}
                />
            )}
        </>
    );
    const row = render({
        className: `feed-row group @container/row flex w-full min-w-0 flex-1 cursor-pointer ${disclosure && !detail ? "items-center" : "items-start"} gap-x-(--feed-gap) text-left text-sm [--feed-gap:0.5rem] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 sm:[--feed-gap:0.75rem] ${accessory ? "min-h-16 px-3 py-2.5 @max-[18rem]:pe-0" : "relative p-3 transition-colors duration-150 hover:bg-white/6 motion-reduce:transition-none"}`,
        children: content,
    });
    if (!accessory) return row;
    return (
        <div className="action-row @container min-w-0 items-start [--arrow-inset:0.75rem]">
            {row}
            <div className="flex min-h-16 shrink-0 items-center">{accessory}</div>
        </div>
    );
}
