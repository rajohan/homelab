import type { MiraQuota } from "@homelab/contracts/mira";
import { ActivityPanel, Popover, Timestamp } from "@homelab/ui";
import { Gauge } from "lucide-react";
import { useSyncExternalStore } from "react";

/** The share left, in percent, at or below which a quota counts as low. */
const LOW_PERCENT = 20;

function subscribeClock(notify: () => void) {
    const timer = setInterval(notify, 10_000);
    return () => clearInterval(timer);
}
function readClock() {
    return Math.floor(Date.now() / 10_000) * 10_000;
}

/** Read a window's length from the end of its label.
 * @param label - The window's label, such as `codex · 5h`.
 * @returns Its length in hours, or nothing when the label names none.
 */
function windowHours(label: string) {
    return /(?:^| · )(\d+(?:\.\d+)?)h$/.exec(label)?.[1];
}

/** Read a window's length for ordering, which puts windows without one last.
 * @param label - The window's label.
 * @returns Its length in hours, or infinity when the label names none.
 */
function sortHours(label: string) {
    return Number(windowHours(label) ?? Infinity);
}

function windowDuration(label: string) {
    const hours = windowHours(label);
    if (!hours) return null;
    return Number(hours) >= 24 && Number(hours) % 24 === 0
        ? `${Number(hours) / 24}d`
        : `${hours}h`;
}

/** Show the allowance the provider of the chosen model reports, with freshness and
 * explicit missing-data states.
 * @returns Compact quota windows that do not imply that model access is guaranteed.
 */
export function ProviderQuota({
    quotas,
    provider,
    fresh,
    showSummary = false,
    now,
}: {
    readonly quotas: MiraQuota[];
    /** The account that runs the chosen model, as its models name it. */
    readonly provider: string | undefined;
    readonly fresh: boolean;
    /** Keep the remaining allowance visible outside the compact chat toolbar. */
    readonly showSummary?: boolean;
    readonly now?: number;
}) {
    const clock = useSyncExternalStore(subscribeClock, readClock, readClock);
    const quota = quotas.find((entry) => entry.provider === provider);
    const title = quota ? `${quota.name} quota` : "Quota";
    const observed = Date.parse(quota?.observedAt ?? "");
    const stale =
        !fresh || !Number.isFinite(observed) || (now ?? clock) - observed >= 90_000;
    // Each limit's windows read from the shortest, in the order the limits are reported.
    const reported = quota?.windows ?? [];
    const limits = [...new Set(reported.map((entry) => entry.label.split(" · ")[0]))];
    const limit = (label: string) => limits.indexOf(label.split(" · ")[0]);
    const windows = reported.toSorted(
        (a, b) =>
            limit(a.label) - limit(b.label) ||
            sortHours(a.label) - sortHours(b.label) ||
            0
    );
    const available = !stale && windows.length > 0;
    const remaining = available
        ? Math.round(Math.min(...windows.map((entry) => entry.remainingPercent)))
        : null;
    const durations = windows.map((entry) => windowDuration(entry.label));
    const paired =
        available &&
        windows.length === 2 &&
        durations.every(Boolean) &&
        durations[0] !== durations[1] &&
        windows[0]?.label.split(" · ")[0] === windows[1]?.label.split(" · ")[0];
    const onlyDuration = windows.length === 1 ? durations[0] : null;
    const periodPrefix = onlyDuration ? `${onlyDuration} · ` : "";
    const compact =
        remaining === null ? "Quota unavailable" : `${periodPrefix}${remaining}% left`;
    // With too little room for its words the quota shows its gauge alone: amber when it
    // is unknown or low, red when it is spent.
    let warning = "";
    if (remaining === 0) warning = "text-red-300";
    else if (remaining === null || remaining <= LOW_PERCENT) warning = "text-amber-300";
    const summary = paired
        ? windows
              .map(
                  (entry, index) =>
                      `${durations[index]} · ${Math.round(entry.remainingPercent)}% left`
              )
              .join(", ")
        : compact;
    return (
        <Popover
            label={`${title} · ${summary}`}
            triggerStyle="label"
            triggerClassName="min-h-11 px-1.5 py-1 sm:min-h-11 @max-[36rem]/chat-tools:min-w-11 @max-[36rem]/chat-tools:justify-center"
            layout="feed"
            panelClassName="w-[min(21rem,calc(100vw-1rem))]"
            trigger={
                <span className="inline-flex items-center gap-1.5 text-xs font-medium text-primary-300">
                    <Gauge
                        aria-hidden="true"
                        size={14}
                        className={
                            warning
                                ? `${warning} @min-[36rem]/chat-tools:text-inherit`
                                : undefined
                        }
                    />
                    {showSummary ? (
                        <span className="tabular-nums">{compact}</span>
                    ) : (
                        <>
                            {remaining !== null && (
                                <span className="hidden tabular-nums @min-[16rem]/chat-tools:@max-[36rem]/chat-tools:inline">
                                    {remaining}% left
                                </span>
                            )}
                            <span
                                className={
                                    paired
                                        ? "hidden"
                                        : "hidden @min-[36rem]/chat-tools:inline"
                                }
                            >
                                {compact}
                            </span>
                            {paired && (
                                <span className="hidden items-center gap-2.5 @min-[36rem]/chat-tools:inline-flex">
                                    {windows.map((entry, index) => (
                                        <span
                                            key={entry.label}
                                            className="flex items-baseline gap-1"
                                        >
                                            <span className="text-primary-400">
                                                {durations[index]}
                                            </span>
                                            <span className="tabular-nums">
                                                {Math.round(entry.remainingPercent)}%
                                            </span>
                                        </span>
                                    ))}
                                </span>
                            )}
                        </>
                    )}
                </span>
            }
        >
            {({ close }) => (
                <ActivityPanel title={title} icon={Gauge} onClose={close}>
                    <div className="space-y-3 text-xs text-primary-300">
                        {windows.length === 0 ? (
                            <p>Quota unavailable</p>
                        ) : (
                            <>
                                {stale && (
                                    <p>Last reported values · refresh unavailable</p>
                                )}
                                {windows.map((window) => (
                                    <div key={window.label}>
                                        <p className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
                                            <span className="min-w-0 wrap-break-word">
                                                {window.label.replace(
                                                    /\d+(?:\.\d+)?h$/,
                                                    (period) =>
                                                        windowDuration(window.label) ??
                                                        period
                                                )}
                                            </span>
                                            <span className="font-semibold text-primary-100 tabular-nums">
                                                {Math.round(window.remainingPercent)}%
                                                left
                                            </span>
                                        </p>
                                        <div className="my-1 h-2 overflow-hidden rounded-full bg-primary-800">
                                            <meter
                                                aria-label={`${window.label} remaining`}
                                                min={0}
                                                max={100}
                                                value={window.remainingPercent}
                                                className="sr-only"
                                            />
                                            <div
                                                aria-hidden="true"
                                                className="h-full rounded-full bg-accent-400"
                                                style={{
                                                    width: `${window.remainingPercent}%`,
                                                }}
                                            />
                                        </div>
                                        {window.resetsAt && (
                                            <p>
                                                Resets{" "}
                                                <Timestamp value={window.resetsAt} />
                                            </p>
                                        )}
                                        {/* A window the provider reported during a run
                                            is as old as that run. */}
                                        {window.observedAt && (
                                            <p>
                                                Reported{" "}
                                                <Timestamp value={window.observedAt} />
                                            </p>
                                        )}
                                    </div>
                                ))}
                            </>
                        )}
                    </div>
                </ActivityPanel>
            )}
        </Popover>
    );
}
