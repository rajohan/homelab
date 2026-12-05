import type { MiraCodeJob } from "@homelab/contracts/miraCodeJobs";
import {
    ActionGroup,
    Badge,
    Button,
    Card,
    ErrorNotice,
    formatDateTime,
    Modal,
    SectionHeader,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { File, Play, ScrollText, Server, Square } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import {
    codeJobCleanupLabels,
    codeJobPhaseLabels,
    codeJobTones,
} from "./codeJobPresentation";
import { MessageAttachments } from "./MessageAttachments";

/**
 * Review exact code execution or follow its durable status after reconnecting.
 * @returns Bounded status, logs, results and cancellation controls.
 */
export function CodeJobDetails({
    job: initial,
    onClose,
}: {
    readonly job: MiraCodeJob;
    readonly onClose: () => void;
}) {
    const query = useQuery({
        queryKey: ["operations", "mira", "code_jobs", initial.id],
        queryFn: () => api.mira.codeJobs.read.query({ id: initial.id }),
        initialData: initial,
        refetchInterval: 3000,
    });
    const job = initial.state === "draft" ? initial : query.data;
    const changed = initial.state === "draft" && query.data.version !== initial.version;
    const approve = useOperation(() =>
        api.mira.codeJobs.approve.mutate({
            id: job.id,
            version: job.version,
            contentHash: job.contentHash,
            reviewedContent: job.content,
        })
    );
    const cancel = useOperation(() =>
        api.mira.codeJobs.cancel.mutate({ id: job.id, version: job.version })
    );
    const cancelJob = async () => {
        await cancel.mutateAsync(undefined);
        if (initial.state === "draft") onClose();
        else await query.refetch();
    };
    const busy = approve.isPending || cancel.isPending;
    const canCancel =
        !job.cancelRequested &&
        ["not_needed", "pending"].includes(job.cleanup) &&
        ["draft", "queued", "running", "needs_attention"].includes(job.state);
    return (
        <Modal
            title={
                job.state === "draft"
                    ? "Approve code execution"
                    : "Code execution details"
            }
            onClose={onClose}
            size="detail"
            dismissible={!busy}
        >
            <div className="space-y-4">
                <Card className="space-y-4">
                    <SectionHeader
                        title={job.content.title}
                        icon={Server}
                        badge={
                            <Badge tone={codeJobTones[job.state]}>
                                {job.state.replaceAll("_", " ")}
                            </Badge>
                        }
                    />
                    <dl className="grid gap-3 text-sm sm:grid-cols-2">
                        <div>
                            <dt className="text-primary-400">Code execution</dt>
                            <dd>Main · local</dd>
                        </div>
                        <div>
                            <dt className="text-primary-400">Progress</dt>
                            <dd>{codeJobPhaseLabels[job.phase] ?? "Unknown"}</dd>
                        </div>
                        <div>
                            <dt className="text-primary-400">Sandbox cleanup</dt>
                            <dd>{codeJobCleanupLabels[job.cleanup]}</dd>
                        </div>
                        {job.exitCode !== null && (
                            <div>
                                <dt className="text-primary-400">Exit code</dt>
                                <dd>{job.exitCode}</dd>
                            </div>
                        )}
                        <div>
                            <dt className="text-primary-400">Created</dt>
                            <dd>{formatDateTime(job.createdAt)}</dd>
                        </div>
                    </dl>
                    {job.cancelRequested && job.cleanup === "pending" && (
                        <p className="text-sm text-primary-300">
                            Cancellation requested. Waiting for sandbox cleanup.
                        </p>
                    )}
                    {job.message && (
                        <p className="text-sm text-primary-300">{job.message}</p>
                    )}
                    <pre className="max-h-72 overflow-auto rounded-lg border border-primary-700 bg-surface-card p-3 text-sm wrap-anywhere whitespace-pre-wrap">
                        {job.content.command}
                    </pre>
                </Card>
                {job.state === "draft" && (
                    <p className="text-sm text-primary-300">
                        Run the fixed Homelab checks on Main in an isolated container with
                        the selected files and public source. Checks stop after ten
                        minutes, then the container is removed.
                    </p>
                )}
                {(job.content.inputs.length > 0 || job.content.outputs.length > 0) && (
                    <Card className="space-y-3">
                        <SectionHeader title="Selected files" icon={File} />
                        <p className="text-sm wrap-anywhere text-primary-300">
                            Inputs:{" "}
                            {job.content.inputs.map((file) => file.name).join(", ") ||
                                "None"}
                        </p>
                        {job.content.inputs.length > 0 && (
                            <MessageAttachments
                                ids={job.content.inputs.map((file) => file.id)}
                            />
                        )}
                        <p className="text-sm wrap-anywhere text-primary-300">
                            Results: {job.content.outputs.join(", ") || "None"}
                        </p>
                        {job.files.length > 0 && (
                            <MessageAttachments ids={job.files.map((file) => file.id)} />
                        )}
                    </Card>
                )}
                {(job.stdout || job.stderr || job.output) && (
                    <Card className="space-y-3">
                        <SectionHeader title="Logs" icon={ScrollText} />
                        {(
                            [
                                ["Standard output", job.stdout],
                                ["Standard error", job.stderr],
                                ["Combined output", job.output],
                            ] as const
                        )
                            .filter(([, text]) => text)
                            .map(([label, text]) => (
                                <div key={label}>
                                    <p className="mb-2 text-xs text-primary-400">
                                        {label}
                                    </p>
                                    <pre className="max-h-72 overflow-auto rounded-lg border border-primary-700 bg-surface-card p-3 text-xs wrap-anywhere whitespace-pre-wrap">
                                        {text}
                                    </pre>
                                </div>
                            ))}
                    </Card>
                )}
                {changed && (
                    <p className="text-sm text-primary-300">
                        This job changed. Close it and review the current version before
                        starting.
                    </p>
                )}
                {(query.error || approve.error || cancel.error) && (
                    <ErrorNotice error={query.error ?? approve.error ?? cancel.error} />
                )}
                {(job.state === "draft" || canCancel) && (
                    <ActionGroup>
                        {canCancel && (
                            <Button
                                icon={Square}
                                variant="danger"
                                busy={cancel.isPending}
                                disabled={busy}
                                onClick={() => void cancelJob().catch(() => {})}
                            >
                                Cancel job
                            </Button>
                        )}
                        {job.state === "draft" && (
                            <Button
                                icon={Play}
                                busy={approve.isPending}
                                disabled={busy || changed}
                                onClick={() =>
                                    void approve
                                        .mutateAsync(undefined)
                                        .then(onClose)
                                        .catch(() => {})
                                }
                            >
                                Approve and run on Main
                            </Button>
                        )}
                    </ActionGroup>
                )}
            </div>
        </Modal>
    );
}
