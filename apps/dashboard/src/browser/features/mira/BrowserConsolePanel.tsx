import { IconButton } from "@homelab/ui";
import { Ban, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { BrowserConsoleEntry } from "./browserConsole";

const tone: Record<BrowserConsoleEntry["level"], string> = {
    debug: "text-primary-500",
    log: "text-primary-200",
    info: "text-sky-300",
    warning: "text-amber-300",
    error: "text-red-300",
};
const filters = [
    { id: "all", label: "All" },
    { id: "warning", label: "Warnings" },
    { id: "error", label: "Errors" },
] as const;

function clock(time: number | null | undefined) {
    return time === undefined || time === null
        ? ""
        : new Date(time).toLocaleTimeString(undefined, { hour12: false });
}

/** Show what the page in the tab on show wrote to its console.
 * @returns A panel under the browser with the newest lines last.
 */
export function BrowserConsolePanel({
    lines,
    onClear,
    onClose,
}: {
    readonly lines: readonly BrowserConsoleEntry[];
    readonly onClear: () => void;
    readonly onClose: () => void;
}) {
    const [filter, setFilter] = useState<(typeof filters)[number]["id"]>("all");
    const list = useRef<HTMLOListElement>(null);
    // The list follows its newest line unless the operator scrolled up to read.
    const following = useRef(true);
    const shown = lines.filter(
        (line) =>
            filter === "all" ||
            line.level === "error" ||
            (filter === "warning" && line.level === "warning")
    );
    const newest = shown.at(-1)?.n;
    useEffect(() => {
        const element = list.current;
        if (element && following.current) element.scrollTop = element.scrollHeight;
    }, [newest, filter]);
    return (
        <section
            aria-label="Page console"
            className="flex h-56 shrink-0 flex-col border-t border-primary-700 bg-surface-panel"
        >
            <header className="flex items-center gap-2 border-b border-primary-800 px-2 py-1">
                <h3 className="text-xs font-medium text-primary-200">Console</h3>
                <fieldset aria-label="Lines to show" className="flex gap-1">
                    {filters.map((choice) => (
                        <button
                            key={choice.id}
                            type="button"
                            aria-pressed={filter === choice.id}
                            onClick={() => setFilter(choice.id)}
                            className={`rounded px-2 py-0.5 text-xs ${filter === choice.id ? "bg-primary-700 text-primary-50" : "text-primary-400 hover:text-primary-100"}`}
                        >
                            {choice.label}
                        </button>
                    ))}
                </fieldset>
                <span className="ml-auto text-xs text-primary-500">
                    {shown.length} {shown.length === 1 ? "line" : "lines"}
                </span>
                <IconButton label="Clear console" icon={Ban} onClick={onClear} />
                <IconButton label="Close console" icon={X} onClick={onClose} />
            </header>
            {shown.length === 0 ? (
                <p className="p-3 text-xs text-primary-500">
                    The page has written nothing to its console.
                </p>
            ) : (
                <ol
                    ref={list}
                    onScroll={(event) => {
                        const element = event.currentTarget;
                        following.current =
                            element.scrollHeight -
                                element.scrollTop -
                                element.clientHeight <
                            24;
                    }}
                    className="min-h-0 flex-1 overflow-y-auto font-mono text-xs"
                >
                    {shown.map((line) => (
                        <li
                            key={line.n}
                            className="flex gap-2 border-b border-primary-900 px-2 py-0.5"
                        >
                            <time className="shrink-0 text-primary-600">
                                {clock(line.time)}
                            </time>
                            <span
                                className={`min-w-0 flex-1 wrap-anywhere whitespace-pre-wrap ${tone[line.level]}`}
                            >
                                <span className="sr-only">{line.level}: </span>
                                {line.text}
                            </span>
                            {line.source && (
                                <span className="max-w-1/3 shrink-0 truncate text-primary-500">
                                    {line.source}
                                </span>
                            )}
                        </li>
                    ))}
                </ol>
            )}
        </section>
    );
}
