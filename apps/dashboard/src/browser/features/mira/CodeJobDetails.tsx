import type { MiraCodeJob } from "@homelab/contracts/miraCodeJobs";
import { ActionGroup, Button, ErrorNotice } from "@homelab/ui";
import { Play, Square } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { CodeJobReport } from "./CodeJobReport";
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
                <CodeJobReport job={job} />
                {job.state === "draft" && (
                    <p className="text-sm text-primary-300">
                        Run the fixed Homelab checks on Main in an isolated container with
                        the selected files and public source. Checks stop after ten
                        minutes, then the container is removed.
                    </p>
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
