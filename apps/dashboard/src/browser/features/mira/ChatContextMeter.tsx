import type { MiraContext } from "@homelab/contracts/mira";
import { ActivityPanel, Popover, Timestamp } from "@homelab/ui";
import { ChartPie, ScrollText } from "lucide-react";

const compact = new Intl.NumberFormat("en", {
    notation: "compact",
    maximumFractionDigits: 1,
});
const number = new Intl.NumberFormat("en");

/** Open the last measured model request. Cached tokens count as input only once.
 * @param props.context - The latest provider measurement, including its model and actual limit.
 * @param props.runId - The latest run, which may not have reported usage yet.
 * @returns A compact meter and keyboard-accessible token breakdown when there is a reading.
 */
export function ChatContextMeter({
    context,
    runId,
}: {
    readonly context: MiraContext | null | undefined;
    readonly runId?: string | undefined;
}) {
    if (!context) return null;
    const {
        tokens,
        window: limit,
        compactAt,
        inputTokens: input,
        cachedInputTokens: cached,
        outputTokens: output,
    } = context;
    const capacity = limit && limit > 0 ? limit : null;
    const ratio = capacity ? Math.min(1, tokens / capacity) : null;
    const value = ratio === null ? compact.format(tokens) : Math.round(ratio * 100) + "%";
    const parts: { label: string; count: number; tint: string }[] = [];
    if (input !== null && output !== null && input + output === tokens) {
        const reused = cached !== null && cached >= 0 && cached <= input ? cached : 0;
        parts.push({
            label: reused ? "New input" : "Input",
            count: input - reused,
            tint: "bg-accent-400",
        });
        if (reused)
            parts.push({ label: "Cached input", count: reused, tint: "bg-teal-400" });
        parts.push({ label: "Output", count: output, tint: "bg-violet-400" });
    } else {
        parts.push({ label: "Used", count: tokens, tint: "bg-accent-400" });
    }
    if (capacity)
        parts.push({
            label: "Available",
            count: Math.max(0, capacity - tokens),
            tint: "bg-primary-600",
        });
    const limitLabel = capacity ? ` of ${number.format(capacity)}` : "";
    const warning = capacity && tokens >= Math.min(compactAt || capacity, capacity * 0.9);
    return (
        <Popover
            label={`Context window · ${number.format(tokens)}${limitLabel} tokens`}
            triggerStyle="label"
            layout="feed"
            triggerClassName="min-h-11 min-w-11 px-1.5 py-1 sm:min-h-11"
            panelClassName="w-[min(21rem,calc(100vw-1rem))]"
            trigger={
                <span
                    className={`flex items-center gap-1.5 text-xs font-medium tabular-nums ${warning ? "text-amber-300" : "text-primary-300"}`}
                >
                    {ratio === null ? (
                        <ScrollText size={15} aria-hidden="true" />
                    ) : (
                        <svg
                            width="16"
                            height="16"
                            viewBox="0 0 20 20"
                            className="shrink-0 -rotate-90"
                            aria-hidden="true"
                            fill="none"
                            strokeWidth="3"
                        >
                            <circle
                                cx="10"
                                cy="10"
                                r="8"
                                className="stroke-primary-600"
                            />
                            <circle
                                cx="10"
                                cy="10"
                                r="8"
                                stroke="currentColor"
                                strokeLinecap="round"
                                pathLength="100"
                                strokeDasharray={`${ratio * 100} 100`}
                                className="motion-safe:transition-[stroke-dasharray]"
                            />
                        </svg>
                    )}
                    <span className="hidden @min-[12rem]/chat-tools:inline">
                        {value}
                        <span className="hidden @min-[26rem]/chat-tools:inline">
                            {capacity ? " context" : " tokens"}
                        </span>
                    </span>
                </span>
            }
        >
            {({ close }) => (
                <ActivityPanel title="Context window" icon={ChartPie} onClose={close}>
                    <div className="grid gap-1">
                        <span className="text-xs wrap-anywhere text-primary-400">
                            {runId && context.runId && runId !== context.runId
                                ? "Previous run"
                                : "Last request"}
                            {context.model && " · " + context.model}
                        </span>
                        <div className="flex flex-wrap items-baseline gap-x-2 text-sm text-primary-300 tabular-nums">
                            <strong className="text-2xl font-semibold tracking-tight text-primary-50">
                                {number.format(tokens)}
                            </strong>
                            {limitLabel} tokens
                        </div>
                    </div>
                    {!!capacity && (
                        <div
                            aria-hidden="true"
                            className="token-strip flex h-6 shrink-0 overflow-hidden"
                        >
                            {parts.map((part) => (
                                <span
                                    key={part.label}
                                    className={`${part.tint} motion-safe:transition-[flex-grow] motion-safe:duration-300`}
                                    style={{ flexGrow: part.count }}
                                />
                            ))}
                        </div>
                    )}
                    <dl className="grid gap-2 text-sm">
                        {parts.map(({ label, count, tint }) => (
                            <div key={label} className="flex justify-between gap-2">
                                <dt className="flex items-center gap-2 text-primary-300">
                                    <span className={`size-2.5 rounded-[3px] ${tint}`} />
                                    {label}
                                </dt>
                                <dd className="tabular-nums">{number.format(count)}</dd>
                            </div>
                        ))}
                    </dl>
                    {(!!compactAt || context.reportedAt) && (
                        <div className="grid gap-1.5 border-t border-white/10 pt-3 text-xs text-primary-400 tabular-nums">
                            {!!compactAt && (
                                <p className="flex flex-wrap justify-between gap-x-2">
                                    <span>Auto-compact target</span>
                                    <span>{number.format(compactAt)} tokens</span>
                                </p>
                            )}
                            {context.reportedAt && (
                                <Timestamp value={context.reportedAt} />
                            )}
                        </div>
                    )}
                </ActivityPanel>
            )}
        </Popover>
    );
}
