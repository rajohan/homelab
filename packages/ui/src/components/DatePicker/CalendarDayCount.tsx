import { cn } from "../../lib/classNames";

/** Show the total for a compact date with no room for event titles.
 * @param props - Appointment count and responsive visibility. The day button supplies the accessible name.
 * @returns A reserved line with a marker for one appointment or a small count for several.
 */
export function CalendarDayCount({
    count,
    className,
}: {
    readonly count: number;
    readonly className?: string;
}) {
    return (
        <span
            aria-hidden="true"
            className={cn("flex h-3 items-center justify-center", className)}
        >
            {count === 1 ? (
                <span className="size-1.5 rounded-full bg-accent-300" />
            ) : (
                count > 1 && (
                    <span className="inline-flex min-w-4 items-center justify-center rounded bg-accent-400/20 px-0.5 text-[0.6875rem] leading-3 font-semibold text-accent-200">
                        {count > 99 ? "99+" : count}
                    </span>
                )
            )}
        </span>
    );
}
