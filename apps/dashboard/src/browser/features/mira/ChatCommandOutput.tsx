import { ErrorNotice, LoadingState, Modal, SyntaxSource } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Terminal } from "lucide-react";

import { api } from "../../api/client";
import type { ActivityRow } from "./ChatActivityRow";

/** Read retained output only when the operator opens the command in its original run.
 * @returns The full display command, recorded exit code and available output streams.
 */
export function ChatCommandOutput({
    runId,
    row,
    command,
    onClose,
}: {
    readonly runId: string;
    readonly row: ActivityRow;
    readonly command: NonNullable<ActivityRow["command"]>;
    readonly onClose: () => void;
}) {
    const output = useQuery({
        queryKey: [
            "operations",
            "mira",
            "command-output",
            runId,
            row.id,
            row.state,
            command.hasOutput,
        ],
        queryFn: ({ signal }) =>
            api.mira.activityCommand.query({ id: runId, receiptId: row.id }, { signal }),
        enabled: command.hasOutput,
    });
    const channels = [
        ["Standard output", output.data?.stdout],
        ["Standard error", output.data?.stderr],
        ["Output", output.data?.log],
    ] as const;
    return (
        <Modal
            title="Command output"
            icon={Terminal}
            onClose={onClose}
            size="wide"
            description={[
                command.target,
                command.exitCode === null ? undefined : `Exit ${command.exitCode}`,
            ]
                .filter(Boolean)
                .join(" · ")}
        >
            <div className="min-w-0 space-y-4">
                <div
                    aria-label="Command"
                    className="overflow-hidden rounded-lg border border-primary-700 bg-surface-card"
                >
                    <SyntaxSource language="shell" source={command.text} />
                </div>
                {command.hasOutput && output.isPending && (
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
                {command.withheld && (
                    <p className="text-sm text-primary-300">
                        Sensitive content was withheld.
                    </p>
                )}
                {command.truncated && (
                    <p className="text-sm text-primary-300">
                        Only part of the command or its output was retained.
                    </p>
                )}
                {!command.hasOutput && !command.withheld && (
                    <p className="text-sm text-primary-300">
                        {row.state === "running"
                            ? "Waiting for output…"
                            : "No output was recorded."}
                    </p>
                )}
            </div>
        </Modal>
    );
}
