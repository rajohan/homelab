import type { HttpContracts } from "@homelab/contracts/generated/http";
import { useReducer } from "react";

export type BrowserConsoleEntry =
    HttpContracts["browserViewerConsole"]["output"]["entries"][number];

/** New console lines of the tab on show. A reset means the view moved to another tab. */
export interface BrowserConsoleBatch {
    readonly reset: boolean;
    readonly entries: readonly BrowserConsoleEntry[];
}

/** The most lines the panel keeps. Older ones leave first. */
const kept = 500;
const levels = new Set<unknown>(["debug", "log", "info", "warning", "error"]);

/** Check console lines that arrived over the picture stream.
 * @param value - The parsed body of a console message.
 * @returns The batch, or null when it is not one.
 */
export function browserConsoleBatch(value: unknown): BrowserConsoleBatch | null {
    if (typeof value !== "object" || value === null) return null;
    const { reset, entries } = value as { reset?: unknown; entries?: unknown };
    if (typeof reset !== "boolean" || !Array.isArray(entries)) return null;
    const lines: BrowserConsoleEntry[] = [];
    for (const entry of entries as unknown[]) {
        if (typeof entry !== "object" || entry === null) return null;
        const { n, level, text, source, time } = entry as Record<string, unknown>;
        if (
            typeof n !== "number" ||
            !Number.isSafeInteger(n) ||
            !levels.has(level) ||
            typeof text !== "string"
        )
            return null;
        lines.push({
            n,
            level: level as BrowserConsoleEntry["level"],
            text,
            ...(typeof source === "string" ? { source } : {}),
            ...(typeof time === "number" && Number.isSafeInteger(time) ? { time } : {}),
        });
    }
    return { reset, entries: lines };
}

type Change = BrowserConsoleBatch | "clear";

function next(lines: readonly BrowserConsoleEntry[], change: Change) {
    if (change === "clear") return [];
    const last = change.reset ? 0 : (lines.at(-1)?.n ?? 0);
    const fresh = change.entries.filter((entry) => entry.n > last);
    if (!change.reset && fresh.length === 0) return lines;
    return [...(change.reset ? [] : lines), ...fresh].slice(-kept);
}

/** Keep the console lines of the tab on show while the browser pane is open.
 * @returns The lines, oldest first, and one function that takes a batch or clears them.
 */
export function useBrowserConsole() {
    const [lines, change] = useReducer(next, []);
    return { lines, change };
}
