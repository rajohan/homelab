import { toolLabel } from "@homelab/contracts/miraChatCommand";
import { Badge, CompactFilePath, formatDateTimeParts, MarkdownText } from "@homelab/ui";
import { ChevronRight, NotebookPen, Search, Terminal, Wrench } from "lucide-react";
import { useState } from "react";

import type { api } from "../../api/client";
import { chatActivityAction, chatActivityRowHover } from "./chatActivityStyles";
import { ChatCommandOutput } from "./ChatCommandOutput";
import { toolOutcome } from "./statusTone";

export type ActivityRow = Awaited<
    ReturnType<typeof api.mira.activity.query>
>["rows"][number];

/** Keep notes and tool receipts compact, with an inspectable command when one was recorded.
 * @returns A single timeline entry and its on-demand command transcript.
 */
export function ChatActivityRow({
    row,
    progress,
}: {
    readonly row: ActivityRow;
    readonly progress: string | undefined;
}) {
    const [open, setOpen] = useState(false);
    const time = formatDateTimeParts(row.createdAt).join(" · ");
    const iconStyle = "mt-0.5 shrink-0 text-primary-400";
    if (row.kind === "note")
        return (
            <li
                className={`${chatActivityRowHover} flex items-start gap-2 px-1 py-0.5`}
                title={time}
            >
                <NotebookPen size={14} className={iconStyle} aria-label="Work note" />
                <span className="min-w-0 wrap-anywhere">
                    <MarkdownText>{row.message ?? ""}</MarkdownText>
                </span>
            </li>
        );
    const { label: state, tone } = toolOutcome(row);
    const badge =
        !row.jobStatus && row.state === "succeeded" ? null : (
            <Badge tone={tone}>{state}</Badge>
        );
    const kind = row.command ? (row.command.kind ?? "command") : "tool";
    const Icon = { search: Search, tool: Wrench, command: Terminal }[kind];
    return (
        <li>
            <button
                type="button"
                aria-haspopup="dialog"
                title={time}
                onClick={() => setOpen(true)}
                className={`${chatActivityAction} w-full cursor-pointer flex-wrap focus-visible:outline-accent-300`}
            >
                <Icon size={14} aria-hidden="true" className="shrink-0 text-accent-300" />
                <span
                    className={`min-w-0 flex-[1_1_6rem] truncate text-primary-100 ${kind === "command" ? "font-mono" : ""}`}
                >
                    {row.command?.text ?? toolLabel(row.tool)}
                </span>
                {row.filePath && !row.command && (
                    <CompactFilePath
                        path={row.filePath}
                        className="min-w-0 flex-1 text-primary-300"
                    />
                )}
                {row.command?.target && (
                    <span className="max-w-24 truncate text-primary-400">
                        {row.command.target}
                    </span>
                )}
                {badge}
                {typeof row.command?.exitCode === "number" &&
                    row.command.exitCode !== 0 && (
                        <Badge tone="danger">Exit {row.command.exitCode}</Badge>
                    )}
                <ChevronRight
                    size={13}
                    aria-hidden="true"
                    className="shrink-0 text-primary-400"
                />
                <span className="sr-only">
                    {kind === "command" ? "View command output" : "View details"}
                </span>
            </button>
            {progress && (
                <span className="block px-6 pb-1 text-xs wrap-anywhere text-primary-300">
                    {progress}
                </span>
            )}
            {open && (
                <ChatCommandOutput
                    row={row}
                    progress={progress}
                    stateLabel={state}
                    onClose={() => setOpen(false)}
                />
            )}
        </li>
    );
}
