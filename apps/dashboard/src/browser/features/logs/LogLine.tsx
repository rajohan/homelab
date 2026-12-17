import type { CollectedLogEntry } from "@homelab/contracts/logs";
import { formatDateTimeParts } from "@homelab/ui";

import { resourceLabel } from "../operations/resourceLabel";
import { logIdentifierKeys, logIdentifierLabels } from "./logIdentifierLabels";
import type { logIdentifiers } from "./logLocation";

const tones: Partial<Record<string, { readonly bar: string; readonly text: string }>> = {
    fatal: { bar: "bg-red-400", text: "text-red-300" },
    error: { bar: "bg-red-400", text: "text-red-300" },
    warn: { bar: "bg-amber-400", text: "text-amber-300" },
    info: { bar: "bg-primary-600", text: "text-primary-300" },
};
const quiet = { bar: "bg-transparent", text: "text-primary-500" };
const facts: Partial<Record<string, string>> = { method: "Method", status: "Status" };
const chip =
    "inline-flex max-w-full items-baseline gap-1.5 rounded bg-primary-800 px-1.5 py-0.5 text-[0.7rem] leading-4";

/**
 * Display one collected log record on a single scannable row with its source and identifiers.
 * @returns A record whose source and identifiers narrow the view to related records.
 */
export function LogLine({
    entry,
    today,
    onSelect,
    onSource,
}: {
    readonly entry: CollectedLogEntry;
    readonly today: string;
    readonly onSelect: (field: (typeof logIdentifiers)[number], value: string) => void;
    readonly onSource: (host: string, service: string) => void;
}) {
    const tone = tones[entry.level] ?? quiet;
    const [date, time] = formatDateTimeParts(
        Number(BigInt(entry.timestamp) / 1_000_000n)
    );
    const fields = Object.entries(entry.fields);
    return (
        <article className="relative grid gap-x-3 gap-y-0.5 py-1.5 pr-3 pl-4 hover:bg-primary-800/45 @min-[60rem]/logs:grid-cols-[4.25rem_2.75rem_minmax(0,10rem)_minmax(0,1fr)] @min-[60rem]/logs:items-baseline">
            <span
                aria-hidden="true"
                className={`absolute inset-y-0 left-0 w-0.75 ${tone.bar}`}
            />
            <div className="flex flex-wrap items-baseline gap-x-3 text-xs @min-[60rem]/logs:contents">
                <time
                    title={`${date} · ${time}`}
                    className="font-mono text-primary-400 tabular-nums"
                >
                    {date === today ? time : `${date.slice(0, 5)} ${time}`}
                </time>
                <span className={`font-semibold uppercase ${tone.text}`}>
                    {entry.level === "unknown" ? "—" : entry.level}
                </span>
                <button
                    type="button"
                    title={`Show only ${resourceLabel(entry.service)} on ${resourceLabel(entry.host)}`}
                    onClick={() => onSource(entry.host, entry.service)}
                    className="min-w-0 cursor-pointer truncate rounded text-left text-primary-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                >
                    <span className="text-primary-400">{resourceLabel(entry.host)}</span>
                    <span className="text-primary-500"> / </span>
                    {resourceLabel(entry.service)}
                </button>
            </div>
            <div className="min-w-0">
                <pre className="font-mono text-[0.8rem] leading-5 wrap-anywhere whitespace-pre-wrap text-primary-100">
                    {entry.message}
                </pre>
                {fields.length > 0 && (
                    <ul className="mt-1 flex flex-wrap gap-1.5">
                        {fields.map(([key, value]) => {
                            const field = logIdentifierKeys[key];
                            if (!field)
                                return (
                                    <li key={key} className={chip}>
                                        <span className="text-primary-400">
                                            {facts[key] ?? key}
                                        </span>
                                        <span
                                            className={
                                                key === "status" && Number(value) >= 500
                                                    ? "font-mono text-red-300"
                                                    : "font-mono text-primary-100"
                                            }
                                        >
                                            {value}
                                        </span>
                                    </li>
                                );
                            return (
                                <li key={key} className="max-w-full">
                                    <button
                                        type="button"
                                        title={`Show every record with ${logIdentifierLabels[field].toLowerCase()} ${value}`}
                                        onClick={() => onSelect(field, value)}
                                        className={`${chip} cursor-pointer hover:bg-primary-700 focus-visible:outline-2 focus-visible:outline-accent-300`}
                                    >
                                        <span className="text-primary-400">
                                            {logIdentifierLabels[field]}
                                        </span>
                                        <span className="min-w-0 text-left font-mono text-balance break-all text-accent-200">
                                            {value}
                                        </span>
                                    </button>
                                </li>
                            );
                        })}
                    </ul>
                )}
            </div>
        </article>
    );
}
