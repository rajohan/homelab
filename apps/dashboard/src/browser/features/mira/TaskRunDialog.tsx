import { ConfirmDialog } from "@homelab/ui";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { DashboardMarkdownField } from "./DashboardMarkdownField";

/**
 * Capture explicit task execution intent and preserve its identity through a lost response.
 * @returns A confirmation for starting or continuing the task.
 */
export function TaskRunDialog({
    id,
    title,
    version,
    onClose,
    onStarted,
}: {
    readonly id: string;
    readonly title: string;
    readonly version: number;
    readonly onClose: () => void;
    readonly onStarted: (conversationId: string) => void;
}) {
    const [instructions, setInstructions] = useState("");
    const [submitted, setSubmitted] = useState(false);
    const requestId = useRef(crypto.randomUUID());
    const run = useOperation(() =>
        api.mira.tasks.run.mutate({
            id,
            version,
            requestId: requestId.current,
            instructions,
        })
    );
    return (
        <ConfirmDialog
            title={`Work on ${title}`}
            description="Work uses the linked conversation’s agent and model. Progress is recorded on the task."
            confirmLabel="Start work"
            variant="primary"
            onClose={onClose}
            onConfirm={async () => {
                setSubmitted(true);
                const result = await run.mutateAsync(undefined);
                onStarted(result.conversationId);
            }}
        >
            <DashboardMarkdownField
                label="Additional instructions"
                description="Optional scope or priority for this run."
                value={instructions}
                onChange={setInstructions}
                maxLength={4000}
                disabled={submitted}
            />
        </ConfirmDialog>
    );
}
