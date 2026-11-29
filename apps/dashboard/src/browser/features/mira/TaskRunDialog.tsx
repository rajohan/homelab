import {
    Button,
    ConfirmDialog,
    ErrorNotice,
    FormField,
    MarkdownField,
    Switch,
} from "@homelab/ui";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { CodeTargetSettings } from "./CodeTargetSettings";
import { MiraRunDetails } from "./MiraRunDetails";

/**
 * Capture explicit task execution intent and preserve its identity through a lost response.
 * @returns Shared run inspection for recovery, or an explicit new-work confirmation.
 */
export function TaskRunDialog({
    id,
    title,
    version,
    reviewRunId,
    onClose,
    onStarted,
}: {
    readonly id: string;
    readonly title: string;
    readonly version: number;
    readonly reviewRunId: string | null;
    readonly onClose: () => void;
    readonly onStarted: (conversationId: string) => void;
}) {
    const [instructions, setInstructions] = useState("");
    const [reviewed, setReviewed] = useState(false);
    const [submitted, setSubmitted] = useState(false);
    const [executionTarget, setExecutionTarget] = useState<"main" | "daytona">();
    const requestId = useRef(crypto.randomUUID());
    const run = useOperation(() =>
        api.mira.tasks.run.mutate({
            id,
            version,
            requestId: requestId.current,
            instructions,
            reviewedRunId: null,
            executionTarget,
        })
    );
    const review = useOperation(
        () => api.mira.tasks.reviewRun.mutate({ id, version, runId: reviewRunId! }),
        onClose
    );
    if (reviewRunId)
        return (
            <MiraRunDetails
                id={reviewRunId}
                onClose={onClose}
                actions={
                    <Button
                        disabled={!reviewed}
                        busy={review.isPending}
                        onClick={() => review.mutate(undefined)}
                    >
                        Mark reviewed
                    </Button>
                }
                footer={
                    <div className="space-y-3 border-t border-primary-700 pt-4">
                        <Switch
                            label="I have reviewed this uncertain outcome"
                            description="Check its attempted actions. Each uncertain run must be reviewed before any further task work can start."
                            checked={reviewed}
                            onChange={setReviewed}
                            disabled={review.isPending}
                        />
                        {review.error && <ErrorNotice error={review.error} />}
                    </div>
                }
            />
        );
    return (
        <ConfirmDialog
            title={`Work on ${title}`}
            description="Mira will use the linked conversation and record progress on this task."
            confirmLabel="Start work"
            variant="primary"
            onClose={onClose}
            onConfirm={async () => {
                setSubmitted(true);
                const result = await run.mutateAsync(undefined);
                onStarted(result.conversationId);
            }}
        >
            <CodeTargetSettings
                value={executionTarget}
                onChange={setExecutionTarget}
                disabled={submitted}
                inherit
            />
            <FormField
                label="Additional instructions"
                description="Optional scope or priority for this run."
            >
                <MarkdownField
                    label="Additional instructions"
                    value={instructions}
                    onChange={setInstructions}
                    maxLength={4000}
                    disabled={submitted}
                />
            </FormField>
        </ConfirmDialog>
    );
}
