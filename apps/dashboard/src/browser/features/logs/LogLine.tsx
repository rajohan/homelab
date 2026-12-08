import type { CollectedLogEntry } from "@homelab/contracts/logs";
import { Badge, formatDateTime } from "@homelab/ui";

import { logIdentifierKeys, logIdentifierLabels } from "./logIdentifierLabels";
import type { logIdentifiers } from "./logLocation";

/**
 * Display one collected log record as escaped text with its source and identifiers.
 * @returns A readable record whose identifiers narrow the view to the same request, job or run.
 */
export function LogLine({
    entry,
    onSelect,
}: {
    readonly entry: CollectedLogEntry;
    readonly onSelect: (field: (typeof logIdentifiers)[number], value: string) => void;
}) {
    let tone: "danger" | "warning" | "neutral" = "neutral";
    if (["error", "fatal"].includes(entry.level)) tone = "danger";
    else if (entry.level === "warn") tone = "warning";
    const fields = Object.entries(entry.fields).flatMap(([key, value]) => {
        const field = logIdentifierKeys[key];
        return field ? [{ field, value }] : [];
    });
    return (
        <article className="space-y-1 px-3 py-2">
            <div className="flex flex-wrap items-center gap-2 text-xs text-primary-400">
                <time>
                    {formatDateTime(Number(BigInt(entry.timestamp) / 1_000_000n))}
                </time>
                <Badge tone={tone}>{entry.level}</Badge>
                <span>
                    {entry.host} · {entry.service}
                </span>
            </div>
            <pre className="font-mono text-xs leading-5 wrap-anywhere whitespace-pre-wrap text-primary-200">
                {entry.message}
            </pre>
            {fields.length > 0 && (
                <ul className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-primary-400">
                    {fields.map(({ field, value }) => (
                        <li key={field}>
                            {logIdentifierLabels[field]}{" "}
                            <button
                                type="button"
                                onClick={() => onSelect(field, value)}
                                className="cursor-pointer font-mono wrap-anywhere text-accent-200 underline-offset-2 hover:underline focus-visible:outline-2 focus-visible:outline-accent-300"
                            >
                                {value}
                            </button>
                        </li>
                    ))}
                </ul>
            )}
        </article>
    );
}
