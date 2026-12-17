import { Timer } from "lucide-react";

import { durationLabel } from "../mira/durationLabel";
import { Elapsed } from "../mira/Elapsed";

/** Time only a known run, or the wait from submission while still in the queue.
 * @param props - Recorded boundaries, live state and read freshness.
 * @returns A compact running or final duration, never a growing stale timer.
 */
export function WorkDuration({
    run,
    stale = false,
}: {
    readonly run: {
        readonly createdAt: string;
        readonly startedAt: string | null;
        readonly finishedAt: string | null;
        readonly state: string;
    };
    readonly stale?: boolean;
}) {
    const waiting = run.state === "queued";
    const start = waiting ? run.createdAt : run.startedAt;
    if (!start || !Number.isFinite(Date.parse(start))) return null;
    const live = !run.finishedAt && !stale && (waiting || run.state === "running");
    const end = run.finishedAt ? Date.parse(run.finishedAt) : Number.NaN;
    if (!live && !Number.isFinite(end)) return null;
    return (
        <span className="inline-flex items-center gap-1.5 whitespace-nowrap tabular-nums">
            <Timer size={13} aria-hidden="true" />
            {live ? (
                <Elapsed
                    since={start}
                    label={waiting ? "Waiting since" : "Running since"}
                />
            ) : (
                <>
                    <span className="sr-only">Duration </span>
                    {durationLabel(end - Date.parse(start))}
                </>
            )}
        </span>
    );
}
