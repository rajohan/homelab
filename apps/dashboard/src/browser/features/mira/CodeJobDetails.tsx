import type { MiraCodeJob } from "@homelab/contracts/miraCodeJobs";
import {
    ActionGroup,
    Button,
    Card,
    ErrorNotice,
    SectionHeader,
    Timestamp,
} from "@homelab/ui";
import { File, Play, ScrollText, Server, Square } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { ActionStatus } from "./ActionStatus";
import { codeJobCleanupLabels, codeJobPhase } from "./codeJobPresentation";
import { MessageAttachments } from "./MessageAttachments";
import { type ReviewControls, ReviewModal } from "./ReviewModal";

/**
 * Review exact code execution or follow its durable status after reconnecting.
 * @returns Bounded status, logs, results and cancellation controls.
 */
export function CodeJobDetails({
    job,
    current,
    onClose,
}: ReviewControls & {
    readonly job: MiraCodeJob;
}) {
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
        if (job.state === "draft") onClose();
    };
    const busy = approve.isPending || cancel.isPending;
    const canCancel =
        !job.cancelRequested &&
        ["not_needed", "pending"].includes(job.cleanup) &&
        ["draft", "queued", "running", "needs_attention"].includes(job.state);
    return (
        <ReviewModal
            inline
            current={current}
            title={
                job.state === "draft"
                    ? "Approve code execution"
                    : "Code execution details"
            }
            onClose={onClose}
            busy={busy}
        >
            <div className="space-y-4">
                <Card className="@container/job space-y-4">
                    <SectionHeader
                        title={job.content.title}
                        icon={Server}
                        badge={
                            <ActionStatus
                                state={job.state}
                                cleaning={job.cleanup === "pending"}
                            />
                        }
                    />
                    <dl className="grid gap-x-4 gap-y-2 text-sm wrap-anywhere @min-[17rem]/job:grid-cols-2 [&_dt]:mb-0.5 [&_dt]:text-xs">
                        <div>
                            <dt className="text-primary-400">Host</dt>
                            <dd>Main · local</dd>
                        </div>
                        <div>
                            <dt className="text-primary-400">Progress</dt>
                            <dd>{codeJobPhase(job)}</dd>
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
                            <dd>
                                <Timestamp value={job.createdAt} />
                            </dd>
                        </div>
                    </dl>
                    {job.cancelRequested && job.cleanup === "pending" && (
                        <p className="text-sm text-primary-300">
                            Cancellation requested. Waiting for sandbox cleanup.
                        </p>
                    )}
                    {job.message && (
                        <p className="text-sm wrap-anywhere text-primary-300">
                            {job.message}
                        </p>
                    )}
                    <pre className="max-h-72 overflow-auto rounded-lg border border-primary-700 bg-surface-heading p-3 text-xs leading-relaxed wrap-anywhere whitespace-pre-wrap">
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
                                    <pre className="max-h-72 overflow-auto rounded-lg border border-primary-700 bg-surface-heading p-3 text-xs wrap-anywhere whitespace-pre-wrap">
                                        {text}
                                    </pre>
                                </div>
                            ))}
                    </Card>
                )}
                {(approve.error || cancel.error) && (
                    <ErrorNotice error={approve.error ?? cancel.error} />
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
                                disabled={busy}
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
        </ReviewModal>
    );
}
