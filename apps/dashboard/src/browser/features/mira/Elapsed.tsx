import { formatDateTime, useClock } from "@homelab/ui";

import { durationLabel } from "./durationLabel";

/** Update only a live clock, keeping the log and its controls still.
 * @param props - Timestamp and what started then.
 * @returns A muted elapsed time, excluded from live announcements.
 */
export function Elapsed({
    since,
    label,
}: {
    readonly since: string;
    readonly label: string;
}) {
    const now = useClock("second").getTime();
    const start = Date.parse(since);
    if (!Number.isFinite(start)) return null;
    return (
        <time
            dateTime={since}
            aria-live="off"
            title={label + " · " + formatDateTime(since)}
            className="shrink-0 text-xs font-normal whitespace-nowrap text-primary-400 tabular-nums"
        >
            <span className="sr-only">{label} · </span>
            {durationLabel(now - start)}
        </time>
    );
}
