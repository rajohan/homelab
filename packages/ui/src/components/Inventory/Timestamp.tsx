import { cn } from "../../lib/classNames";
import { formatDateTimeParts } from "../../lib/formatDateTime";

/** Keep local date and time together when possible, omitting the separator on a new line.
 * @param props - An ISO timestamp or epoch milliseconds and optional layout classes.
 * @returns A semantic date and 24-hour time in the viewer's timezone.
 */
export function Timestamp({
    value,
    className,
}: {
    readonly value: string | number;
    readonly className?: string;
}) {
    const instant = new Date(value);
    const [date, time] = formatDateTimeParts(instant);
    return (
        <time
            dateTime={
                Number.isFinite(instant.getTime()) ? instant.toISOString() : undefined
            }
            className={cn(
                "inline-flex max-w-full flex-wrap gap-x-[1em] overflow-clip align-bottom tabular-nums",
                className
            )}
        >
            <span>{date}</span>{" "}
            {/* The separator occupies the gap. On a new line it falls outside the time element. */}
            <span className="relative before:absolute before:inset-e-full before:w-[1em] before:text-center before:content-['·']">
                {time}
            </span>
        </time>
    );
}
