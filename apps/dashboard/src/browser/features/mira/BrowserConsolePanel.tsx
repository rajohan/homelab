import { ChoiceBar, IconButton, Select } from "@homelab/ui";
import { Ban, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { BrowserConsoleEntry } from "./browserConsole";

const tone: Record<BrowserConsoleEntry["level"], string> = {
    debug: "text-primary-400",
    log: "text-primary-200",
    info: "text-sky-300",
    warning: "text-amber-300",
    error: "text-red-300",
};
const filters = [
    { value: "all", label: "All" },
    { value: "warning", label: "Warnings & errors" },
    { value: "error", label: "Errors" },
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
    const [filter, setFilter] = useState<(typeof filters)[number]["value"]>("all");
    const list = useRef<HTMLOListElement>(null);
    // The list follows its newest line unless the operator scrolled up to read.
    const following = useRef(true);
    const shown =
        filter === "all"
            ? lines
            : lines.filter(
                  (line) =>
                      line.level === "error" ||
                      (filter === "warning" && line.level === "warning")
              );
    const noMatches = filter === "error" ? "No errors." : "No warnings or errors.";
    const newest = shown.at(-1)?.n;
    useEffect(() => {
        const element = list.current;
        if (element && following.current) element.scrollTop = element.scrollHeight;
    }, [newest, filter]);
    return (
        <section
            aria-label="Page console"
            className="@container/console flex h-56 max-h-[45%] min-h-28 shrink-0 flex-col border-t border-primary-700 bg-surface-panel"
        >
            <header className="flex items-center gap-1 border-b border-primary-700 px-2 py-1">
                <div className="mr-auto shrink-0 text-xs">
                    <h3 className="font-medium text-primary-100">Console</h3>
                    <span className="text-primary-400 tabular-nums">
                        {shown.length} {shown.length === 1 ? "line" : "lines"}
                    </span>
                </div>
                <div className="min-w-0 @min-[30rem]/console:hidden">
                    <Select
                        compact
                        closeOnWindowBlur
                        label="Lines to show"
                        value={filter}
                        options={filters}
                        onChange={setFilter}
                        className="gap-1 px-2"
                    />
                </div>
                <div className="hidden @min-[30rem]/console:block">
                    <ChoiceBar
                        size="field"
                        label="Lines to show"
                        value={filter}
                        options={filters}
                        onChange={setFilter}
                    />
                </div>
                <IconButton label="Clear console" icon={Ban} onClick={onClear} />
                <IconButton label="Close console" icon={X} onClick={onClose} />
            </header>
            {shown.length === 0 ? (
                <p className="p-3 text-xs text-primary-400">
                    {lines.length === 0 ? "No console messages." : noMatches}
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
                    className="relative min-h-0 flex-1 overflow-y-auto overscroll-contain font-mono text-xs"
                >
                    {shown.map((line) => (
                        <li
                            key={line.n}
                            className="flex gap-2 border-b border-primary-900 px-2 py-0.5"
                        >
                            <time className="shrink-0 text-primary-400">
                                {clock(line.time)}
                            </time>
                            <span
                                className={`min-w-0 flex-1 wrap-anywhere whitespace-pre-wrap ${tone[line.level]}`}
                            >
                                <span className="sr-only">{line.level}: </span>
                                {line.text}
                            </span>
                            {line.source && (
                                <span
                                    title={line.source}
                                    className="max-w-1/3 shrink-0 truncate text-primary-400"
                                >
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
