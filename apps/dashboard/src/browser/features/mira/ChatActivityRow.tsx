import { Badge, CompactFilePath, formatDateTimeParts, MarkdownText } from "@homelab/ui";
import { ChevronRight, NotebookPen, Terminal, Wrench } from "lucide-react";
import { useState } from "react";

import type { api } from "../../api/client";
import { ChatCommandOutput } from "./ChatCommandOutput";
import { miraStatusTone } from "./statusTone";
import { toolLabel } from "./toolLabel";

export type ActivityRow = Awaited<
    ReturnType<typeof api.mira.activity.query>
>["rows"][number];

const toolStates: Record<string, string> = {
    succeeded: "Completed",
    awaiting_approval: "Awaiting approval",
    approved: "Approved",
    rejected: "Rejected",
    expired: "Expired",
    unknown: "Needs review",
    running: "Running",
    failed: "Failed",
};

/** Keep notes and tool receipts compact, with an inspectable command when one was recorded.
 * @returns A single timeline entry and its on-demand command transcript.
 */
export function ChatActivityRow({
    row,
    runId,
}: {
    readonly row: ActivityRow;
    readonly runId: string;
}) {
    const [open, setOpen] = useState(false);
    const time = formatDateTimeParts(row.createdAt).join(" · ");
    const iconStyle = "mt-0.5 shrink-0 text-primary-400";
    if (row.kind === "note")
        return (
            <li className="flex items-start gap-2 px-1 py-0.5" title={time}>
                <NotebookPen size={14} className={iconStyle} aria-label="Work note" />
                <span className="min-w-0 wrap-anywhere">
                    <MarkdownText>{row.message ?? ""}</MarkdownText>
                </span>
            </li>
        );
    const state = toolStates[row.state] ?? row.state;
    const badge =
        row.state === "succeeded" ? null : (
            <Badge tone={miraStatusTone(row.state)}>{state}</Badge>
        );
    if (row.command)
        return (
            <li>
                <button
                    type="button"
                    aria-haspopup="dialog"
                    title={time}
                    onClick={() => setOpen(true)}
                    className="flex w-full cursor-pointer items-center gap-2 rounded p-1 text-left hover:bg-primary-800 focus-visible:outline-accent-300 pointer-coarse:min-h-9"
                >
                    <Terminal
                        size={14}
                        aria-hidden="true"
                        className="shrink-0 text-accent-300"
                    />
                    <code className="min-w-0 flex-1 truncate text-primary-100">
                        {row.command.text}
                    </code>
                    <span className="max-w-24 truncate text-primary-400">
                        {row.command.target}
                    </span>
                    {row.command.exitCode === null
                        ? badge
                        : row.command.exitCode !== 0 && (
                              <Badge tone="danger">Exit {row.command.exitCode}</Badge>
                          )}
                    <ChevronRight
                        size={13}
                        aria-hidden="true"
                        className="shrink-0 text-primary-400"
                    />
                    <span className="sr-only">View command output</span>
                </button>
                {open && (
                    <ChatCommandOutput
                        row={row}
                        command={row.command}
                        runId={runId}
                        onClose={() => setOpen(false)}
                    />
                )}
            </li>
        );
    return (
        <li className="flex items-start gap-2 px-1 py-0.5" title={time}>
            <Wrench size={14} aria-hidden="true" className={iconStyle} />
            <div className="min-w-0">
                <div className="flex flex-wrap items-baseline gap-x-2">
                    <span>{toolLabel(row.tool)}</span>
                    {row.filePath && (
                        <CompactFilePath
                            path={row.filePath}
                            className="flex-1 font-mono text-primary-100"
                        />
                    )}
                    {badge}
                </div>
                {row.message &&
                    [
                        "failed",
                        "unknown",
                        "rejected",
                        "expired",
                        "awaiting_approval",
                    ].includes(row.state) && (
                        <p className="wrap-anywhere whitespace-pre-wrap text-primary-300">
                            {row.message}
                        </p>
                    )}
            </div>
        </li>
    );
}
