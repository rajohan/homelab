import { toolLabel } from "@homelab/contracts/miraChatCommand";
import { Button, ErrorNotice, LoadingState, Modal, SyntaxSource } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { History, Search, Terminal, Wrench } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { RunDetailDialog } from "../jobs/RunDetailDialog";
import { RestartActivityDialog } from "../maintenance/RestartActivityDialog";
import type { ActivityRow } from "./ChatActivityRow";

/** Read retained output only when the operator opens the command in its original run.
 * @returns The full display command, recorded exit code and available output streams.
 */
export function ChatCommandOutput({
    row,
    stateLabel,
    progress,
    onClose,
}: {
    readonly row: ActivityRow;
    readonly stateLabel: string;
    readonly progress: string | undefined;
    readonly onClose: () => void;
}) {
    const message =
        row.jobStatus === "unavailable"
            ? "Job tracking is unavailable. Check the original job before retrying."
            : (progress ?? (row.state === "running" ? null : row.message));
    const command = row.command;
    const receipt = row.maintenanceReceipt;
    const status =
        row.jobStatus || row.state !== "succeeded" || !command ? stateLabel : undefined;
    const [showRestart, setShowRestart] = useState(false);
    const output = useQuery({
        queryKey: [
            "operations",
            "mira",
            "command-output",
            row.runId,
            row.id,
            row.state,
            command?.hasOutput,
        ],
        queryFn: ({ signal }) =>
            api.mira.activityCommand.query(
                { id: row.runId, receiptId: row.id },
                { signal }
            ),
        enabled: command?.hasOutput === true,
    });
    const category = command ? (command.kind ?? "command") : "tool";
    if (receipt && showRestart) {
        const backToActivity = () => setShowRestart(false);
        return receipt.channel === "job" ? (
            <RunDetailDialog id={receipt.jobId} onClose={backToActivity} />
        ) : (
            <RestartActivityDialog
                kind="controller"
                id={receipt.jobId}
                title="Service restart"
                onClose={backToActivity}
            />
        );
    }
    const channels = [
        ["Standard output", output.data?.stdout],
        ["Standard error", output.data?.stderr],
        [
            { tool: "Details", search: "Result", command: "Output" }[category],
            output.data?.log,
        ],
    ] as const;
    const emptyOutput = command
        ? {
              search: "No source list was returned.",
              tool: "No further output was recorded.",
              command: "No output was recorded.",
          }[category]
        : "No further details were recorded for this call.";
    return (
        <Modal
            title={
                { search: "Web search", tool: "Tool details", command: "Command output" }[
                    category
                ]
            }
            icon={{ search: Search, tool: Wrench, command: Terminal }[category]}
            onClose={onClose}
            size="wide"
            description={[
                command?.target || undefined,
                progress ? "Worker active" : status,
                typeof command?.exitCode === "number"
                    ? `Exit ${command.exitCode}`
                    : undefined,
            ]
                .filter(Boolean)
                .join(" · ")}
        >
            <div className="min-w-0 space-y-4">
                {category !== "command" || !command ? (
                    <p className="wrap-anywhere whitespace-pre-wrap text-primary-100">
                        {command?.text ?? toolLabel(row.tool)}
                    </p>
                ) : (
                    <div
                        aria-label="Command"
                        className="overflow-x-auto rounded-lg border border-primary-700 bg-surface-card"
                    >
                        <SyntaxSource language="shell" source={command.text} />
                    </div>
                )}
                {!command && row.filePath && (
                    <p className="font-mono wrap-anywhere">{row.filePath}</p>
                )}
                {message && (
                    <p className="wrap-anywhere whitespace-pre-wrap text-primary-300">
                        {message}
                    </p>
                )}
                {receipt && (
                    <Button
                        icon={History}
                        variant="secondary"
                        onClick={() => setShowRestart(true)}
                    >
                        View restart
                    </Button>
                )}
                {command?.hasOutput && output.isPending && (
                    <LoadingState label="Loading output…" />
                )}
                {output.error && <ErrorNotice error={output.error} />}
                {channels.map(
                    ([label, text]) =>
                        text && (
                            <section key={label} className="min-w-0">
                                <h3 className="mb-1 text-xs font-medium text-primary-300">
                                    {label}
                                </h3>
                                <pre className="rounded-lg bg-surface-card px-4 py-3 font-mono text-xs leading-relaxed wrap-anywhere whitespace-pre-wrap text-primary-100">
                                    {text}
                                </pre>
                            </section>
                        )
                )}
                {command?.withheld && (
                    <p className="text-sm text-primary-300">
                        Sensitive content was withheld.
                    </p>
                )}
                {command?.truncated && (
                    <p className="text-sm text-primary-300">
                        Only part of this activity was retained.
                    </p>
                )}
                {!command?.hasOutput &&
                    !command?.withheld &&
                    !row.filePath &&
                    !message &&
                    !receipt && (
                        <p className="text-sm text-primary-300">
                            {row.state === "running"
                                ? "Waiting for output…"
                                : emptyOutput}
                        </p>
                    )}
            </div>
        </Modal>
    );
}
