import type {
    ApplicationIntent,
    ApplicationSelection,
} from "@homelab/contracts/applications";
import { availableApplicationOperations } from "@homelab/contracts/applications";
import { ConfirmDialog, DropdownMenu, Notice } from "@homelab/ui";
import { Play, RotateCw, Square } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";

const operations = [
    { id: "start", label: "Start", icon: Play },
    { id: "restart", label: "Restart", icon: RotateCw },
    { id: "stop", label: "Stop", icon: Square },
] as const;

/**
 * Confirm a stable application selection before submitting an idempotent worker job.
 * @returns Lifecycle actions whose accepted runs appear in the shared job activity panel.
 */
export function ApplicationActions({
    host,
    selection,
    revision,
    name,
    states,
    relatedApplications = [],
    disabled = false,
}: {
    readonly host: string;
    readonly selection: ApplicationSelection;
    readonly revision: string;
    readonly name: string;
    readonly states: readonly string[];
    readonly relatedApplications?: readonly string[];
    readonly disabled?: boolean;
}) {
    const [review, setReview] = useState<{
        intent: ApplicationIntent;
        name: string;
        verb: string;
        related: readonly string[];
    }>();
    const available = availableApplicationOperations(states);
    const request = useJobOperation((input: ApplicationIntent, signal) =>
        api.applications.request.mutate(input, { signal })
    );
    const intent = review?.intent;
    const changed =
        intent !== undefined &&
        (host !== intent.host ||
            selection.kind !== intent.selection.kind ||
            selection.target !== intent.selection.target ||
            revision !== intent.revision ||
            !available.includes(intent.operation));
    return (
        <>
            <DropdownMenu
                label={`Actions for ${name}`}
                triggerText={selection.kind === "project" ? "Project actions" : undefined}
                triggerClassName={
                    selection.kind === "project"
                        ? "@max-[26rem]/directory:size-11 @max-[26rem]/directory:px-0 @max-[26rem]/directory:[&>span]:sr-only"
                        : undefined
                }
                disabled={
                    disabled || !revision || request.isPending || available.length === 0
                }
                actions={operations
                    .filter((operation) => available.includes(operation.id))
                    .map((operation) => ({
                        ...operation,
                        onSelect: () =>
                            setReview({
                                name,
                                verb: operation.label,
                                related: relatedApplications,
                                intent: {
                                    host,
                                    selection,
                                    revision,
                                    operation: operation.id,
                                    requestId: crypto.randomUUID(),
                                },
                            }),
                    }))}
            />
            {review && intent && (
                <ConfirmDialog
                    title={`${review.verb} ${review.name}?`}
                    description={
                        intent.operation === "start"
                            ? "This starts existing containers with their current images and configuration."
                            : "This interrupts the selected applications."
                    }
                    variant={intent.operation === "start" ? "primary" : "danger"}
                    confirmLabel={review.verb}
                    confirmDisabled={disabled || changed}
                    onClose={() => setReview(undefined)}
                    onConfirm={async () => {
                        await request.mutateAsync(intent);
                        setReview(undefined);
                    }}
                >
                    {!request.isPending && (disabled || changed) ? (
                        <Notice tone="warning">
                            {disabled
                                ? "Controls are unavailable. Wait for a fresh worker report."
                                : "The selection changed. Close this dialog and review it again."}
                        </Notice>
                    ) : (
                        <>
                            {intent.selection.kind === "project" && (
                                <p className="text-sm text-primary-300">
                                    This applies to the entire project, including
                                    containers hidden by filters.
                                </p>
                            )}
                            {intent.selection.kind === "project" &&
                                intent.operation === "restart" && (
                                    <Notice tone="warning">
                                        This also starts any stopped containers in the
                                        project.
                                    </Notice>
                                )}
                            {review.related.length > 0 && (
                                <p className="text-sm wrap-anywhere">
                                    Also affected: {review.related.join(", ")}.
                                    {intent.operation === "restart" &&
                                        " Stopped dependent services stay stopped."}
                                </p>
                            )}
                            {intent.operation !== "start" && (
                                <p className="text-sm text-primary-300">
                                    Partial changes are never retried automatically. Check
                                    the run before trying again.
                                </p>
                            )}
                        </>
                    )}
                </ConfirmDialog>
            )}
        </>
    );
}
