import type { MiraRun } from "@homelab/contracts/mira";
import { toolLabel } from "@homelab/contracts/miraChatCommand";
import { type InfiniteScrollContinuation, MarkdownText } from "@homelab/ui";
import { Activity, Brain, LoaderCircle } from "lucide-react";

import type { api } from "../../api/client";
import { ActivityFeed } from "./ActivityFeed";
import { ChatActivityDisclosure } from "./ChatActivityDisclosure";
import { ChatActivityRow } from "./ChatActivityRow";
import { chatActivityRowHover } from "./chatActivityStyles";
import type { ChatDisplaySettings } from "./chatDisplay";

const phases = {
    thinking: "Thinking…",
    replying: "Writing reply…",
    tool: "Using a tool…",
    starting: "Starting…",
    connecting: "Connecting to ChatGPT…",
    preparing: "Preparing context…",
    compacting: "Compacting context…",
    working: "Working…",
};
/** Present current work and chronological, operator-visible tool receipts and notes.
 * @returns A single expandable timeline plus the run's live status or recorded outcome.
 */
export function ChatActivity({
    run,
    runId,
    rows,
    display,
    total,
    continuation,
    onOpenChange,
}: {
    readonly run: MiraRun | undefined;
    readonly onOpenChange?: ((open: boolean) => void) | undefined;
    readonly runId: string;
    readonly rows: Awaited<ReturnType<typeof api.mira.activity.query>>["rows"];
    readonly display: ChatDisplaySettings;
    readonly total: number;
    readonly continuation: InfiniteScrollContinuation;
}) {
    const active = run?.state === "queued" || run?.state === "running";
    const phase = run?.activity?.phase ?? "working";
    let status = phases[phase];
    if (run?.state === "queued") status = run.message ?? "Waiting for Mira…";
    if (active && run.cancelRequested) status = "Stopping…";
    const liveNote =
        active && display.showActivity && phase === "thinking"
            ? run.activity?.thinking
            : undefined;
    const last = rows.at(-1);
    const lastEvent =
        last?.command?.text ??
        (last?.kind === "tool" ? (last.filePath ?? toolLabel(last.tool)) : last?.message);
    const summary = liveNote || lastEvent || "";
    let summaryFormat: "text" | "code" | "path" = "text";
    if (!liveNote && last?.command) summaryFormat = "code";
    else if (!liveNote && last?.filePath) summaryFormat = "path";
    const show = display.showActivity;
    if (
        run &&
        !active &&
        !run.message &&
        (!show || (rows.length === 0 && !continuation.error))
    )
        return null;
    return (
        <section aria-label="Run activity" className="grid min-w-0 gap-2">
            {active && (
                <output className="flex items-center gap-2 text-xs font-medium text-primary-300">
                    <LoaderCircle
                        size={14}
                        aria-hidden="true"
                        className="text-accent-300 motion-safe:animate-spin"
                    />
                    {status}
                </output>
            )}
            {!active && run?.message && (
                <p className="text-sm text-primary-300">{run.message}</p>
            )}
            {show &&
                (!run || rows.length > 0 || liveNote || Boolean(continuation.error)) && (
                    <div className="min-w-0 overflow-hidden rounded-lg border border-primary-700 bg-surface-heading">
                        <ChatActivityDisclosure
                            label="Activity"
                            icon={Activity}
                            count={total || undefined}
                            summary={summary}
                            summaryFormat={summaryFormat}
                            onOpenChange={onOpenChange}
                        >
                            <ActivityFeed count={rows.length} continuation={continuation}>
                                <ol>
                                    {rows.map((row) => (
                                        <ChatActivityRow
                                            key={row.kind + row.id}
                                            runId={runId}
                                            row={row}
                                        />
                                    ))}
                                    {liveNote &&
                                        !rows.some(
                                            (row) =>
                                                row.kind === "note" &&
                                                row.message === liveNote
                                        ) && (
                                            <li
                                                className={`${chatActivityRowHover} flex gap-2 px-1 py-0.5`}
                                            >
                                                <Brain
                                                    size={14}
                                                    aria-hidden="true"
                                                    className="mt-0.5 shrink-0 text-accent-300"
                                                />
                                                <MarkdownText>{liveNote}</MarkdownText>
                                            </li>
                                        )}
                                </ol>
                            </ActivityFeed>
                        </ChatActivityDisclosure>
                    </div>
                )}
        </section>
    );
}
