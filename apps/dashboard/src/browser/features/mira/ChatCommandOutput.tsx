import {
    Badge,
    Button,
    Inspector,
    QueryStatus,
    SyntaxSource,
    Timestamp,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { History, Search, Terminal, Wrench } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { RunDetailDialog } from "../jobs/RunDetailDialog";
import { RestartActivityDialog } from "../maintenance/RestartActivityDialog";
import { ActivitySources } from "./ActivitySources";
import type { ActivityRow } from "./chatActivityPresentation";
import { CodeJobReceipt } from "./CodeJobReceipt";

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
    const jobLabel =
        row.tool === "mira_backup_propose" ? "View backup job" : "View restart";
    const status =
        row.jobStatus || row.state !== "succeeded" || !command ? stateLabel : undefined;
    const [showResult, setShowResult] = useState(false);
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
    const backToActivity = () => setShowResult(false);
    const channels = [
        ["Standard output", output.data?.stdout],
        ["Standard error", output.data?.stderr],
        [
            { tool: "Details", search: "Result", command: "Output" }[category],
            output.data?.log,
        ],
    ] as const;
    const emptyOutput = {
        search: "No source list was returned.",
        tool: "No further output was recorded.",
        command: "No output was recorded.",
    }[category];
    const detailsAction = (row.codeJobId || receipt) && (
        <Button
            icon={History}
            size="sm"
            variant="secondary"
            onClick={() => setShowResult(true)}
        >
            {row.codeJobId ? "View code run" : jobLabel}
        </Button>
    );
    const result = (
        <>
            {showResult && row.codeJobId && (
                <CodeJobReceipt
                    key={row.codeJobId}
                    id={row.codeJobId}
                    onRequest={onClose}
                    onClose={backToActivity}
                />
            )}
            {showResult &&
                receipt &&
                (receipt.channel === "job" ? (
                    <RunDetailDialog id={receipt.jobId} onClose={backToActivity} />
                ) : (
                    <RestartActivityDialog
                        kind="controller"
                        id={receipt.jobId}
                        title="Service restart"
                        onClose={backToActivity}
                    />
                ))}
        </>
    );
    if (command?.kind === "search") {
        const links = output.data?.sources;
        return (
            <div className="ms-7 me-2 mb-2 grid min-w-0 gap-2 border-s-2 border-accent-400/40 py-1 ps-3">
                {(!links?.length || row.tool !== "web_open") && (
                    <p className="wrap-anywhere whitespace-pre-wrap text-primary-100">
                        {command.text}
                    </p>
                )}
                {message && <p className="wrap-anywhere text-primary-300">{message}</p>}
                {command.hasOutput && (
                    <QueryStatus query={output} label="Loading sources…" />
                )}
                {output.data?.log && (
                    <p className="wrap-anywhere whitespace-pre-wrap text-primary-300">
                        {output.data.log}
                    </p>
                )}
                {links && links.length > 0 && <ActivitySources sources={links} />}
                {command.withheld && <p>Sensitive content was withheld.</p>}
                {command.truncated && <p>Only part of this search was retained.</p>}
                {!command.hasOutput && !command.withheld && !message && (
                    <p className="text-primary-400">
                        {row.state === "running" ? "Waiting for results…" : emptyOutput}
                    </p>
                )}
            </div>
        );
    }
    if (!command)
        return (
            <div className="relative ms-7 me-1 mb-1.5 space-y-2 border-l-2 border-accent-400/40 py-1 ps-3 pe-1">
                <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-primary-400">
                    {!row.jobStatus && row.state === "succeeded" && (
                        <Badge tone="positive">{stateLabel}</Badge>
                    )}
                    <Timestamp value={row.createdAt} />
                </div>
                {row.filePath && (
                    <p className="font-mono wrap-anywhere">{row.filePath}</p>
                )}
                {message && (
                    <p className="wrap-anywhere whitespace-pre-wrap text-primary-200">
                        {message}
                    </p>
                )}
                {!message && !row.filePath && !detailsAction && (
                    <p>
                        {row.state === "running"
                            ? "Waiting for output…"
                            : "No further details were recorded for this call."}
                    </p>
                )}
                {detailsAction}
                {result}
            </div>
        );
    return (
        <Inspector
            returnTo="chat"
            title={
                { search: "Web search", tool: "Tool details", command: "Command output" }[
                    category
                ]
            }
            icon={{ search: Search, tool: Wrench, command: Terminal }[category]}
            onClose={onClose}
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
                {category === "command" ? (
                    <div
                        aria-label="Command"
                        className="overflow-x-auto rounded-lg border border-primary-700 bg-surface-card"
                    >
                        <SyntaxSource language="shell" source={command.text} />
                    </div>
                ) : (
                    <p className="wrap-anywhere whitespace-pre-wrap text-primary-100">
                        {command.text}
                    </p>
                )}
                {message && (
                    <p className="wrap-anywhere whitespace-pre-wrap text-primary-300">
                        {message}
                    </p>
                )}
                {detailsAction}
                {command.hasOutput && (
                    <QueryStatus query={output} label="Loading output…" />
                )}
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
                {command.withheld && (
                    <p className="text-sm text-primary-300">
                        Sensitive content was withheld.
                    </p>
                )}
                {command.truncated && (
                    <p className="text-sm text-primary-300">
                        Only part of this activity was retained.
                    </p>
                )}
                {!command.hasOutput &&
                    !command.withheld &&
                    !row.filePath &&
                    !message &&
                    !receipt &&
                    !row.codeJobId && (
                        <p className="text-sm text-primary-300">
                            {row.state === "running"
                                ? "Waiting for output…"
                                : emptyOutput}
                        </p>
                    )}
            </div>
            {result}
        </Inspector>
    );
}
