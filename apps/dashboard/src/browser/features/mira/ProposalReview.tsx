import type { MiraProposal } from "@homelab/contracts/mira";
import { ActionGroup, Button, ErrorNotice } from "@homelab/ui";
import { Check, CircleX } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

const actions: Record<string, string> = {
    mira_calendar_create: "add a calendar event",
    mira_calendar_update: "edit a calendar event",
    mira_calendar_delete: "remove a calendar event",
    mira_task_create: "create a task",
    mira_task_update: "update a task",
    mira_task_progress: "record task progress",
    mira_memory_create: "save a memory",
};

const labels: Record<string, string> = {
    id: "Reference",
    notes: "Notes",
    allDay: "All day",
    startsAt: "Starts",
    timeZone: "Event time zone",
    operatorReminderAt: "Notify you",
    miraReminderAt: "Wake Mira",
    endsAt: "Ends (exclusive)",
    location: "Location",
    taskId: "Task reference",
    title: "Title",
    description: "Description",
    status: "Status",
    assignee: "Assigned to",
    priority: "Priority",
    labels: "Labels",
    dueAt: "Due",
    completionCriteria: "Completion criteria",
    conversationId: "Linked conversation",
    version: "Expected version",
    text: "Progress",
    content: "Memory",
    target: "Target",
    host: "Host",
    unit: "Service unit",
    impact: "Impact",
    revision: "Plan revision",
    label: "Name",
    command: "Exact command",
    reason: "Purpose",
    timeoutSeconds: "Command timeout (seconds)",
    binding: "Connection fingerprint",
};

function displayValue(value: unknown): string {
    if (value === null || value === "") return "None";
    if (typeof value === "string") return value;
    if (Array.isArray(value))
        return value.length > 0
            ? value.map((entry) => displayValue(entry)).join(", ")
            : "None";
    return JSON.stringify(value) ?? "None";
}

/**
 * Show every immutable proposed field before an explicit human decision.
 * @returns An approval review whose retry keeps the same receipt and argument hash.
 */
export function ProposalReview({
    proposal,
    onClose,
}: {
    readonly proposal: MiraProposal;
    readonly onClose: () => void;
}) {
    const decision = proposal.decision;
    const recipeRevision =
        decision?.kind === "resume_inspection" ? decision.recipeRevision : undefined;
    const decide = useOperation((approve: boolean) =>
        api.mira.proposals.decide.mutate({
            id: proposal.id,
            inputHash: proposal.inputHash,
            approve,
            ...(approve && recipeRevision ? { recipeRevision } : {}),
        })
    );
    const submit = async (approve: boolean) => {
        await decide.mutateAsync(approve);
        onClose();
    };
    const action = actions[proposal.tool];
    let approveLabel = "Approve change";
    let description = action
        ? `Mira proposes to ${action}. Approval covers the fields shown below.`
        : "Ask Mira for a new proposal if this action is still needed.";
    if (decision?.kind === "queue_restart") {
        approveLabel = "Queue restart";
        description =
            "Queue this service restart and follow its result in Worker activity.";
    } else if (decision?.kind === "resume_inspection") {
        approveLabel = "Approve inspection";
        description = decision.recipeName
            ? `Mira will run ${decision.recipeName} and report the result in the conversation.`
            : "Mira will resume this inspection and report the result in the conversation.";
    } else if (decision?.kind === "unavailable") {
        description = decision.reason;
    }
    const canApprove = decision ? decision.kind !== "unavailable" : Boolean(action);
    const fields = Object.entries(proposal.input).filter(
        ([key]) => key !== "permissionEpoch"
    );
    return (
        <section aria-label="Review proposed change">
            <div className="space-y-4">
                <p className="text-sm text-primary-300">{description}</p>
                {proposal.message && (
                    <p className="text-sm text-primary-400">{proposal.message}</p>
                )}
                <dl className="divide-y divide-primary-700 rounded-lg border border-primary-700 bg-surface-card">
                    {fields.map(([key, value]) => (
                        <div key={key} className="space-y-1 p-3">
                            <dt className="text-xs font-medium text-primary-400">
                                {labels[key] ?? key}
                            </dt>
                            <dd className="text-sm wrap-anywhere whitespace-pre-wrap text-primary-100">
                                {displayValue(value)}
                            </dd>
                        </div>
                    ))}
                </dl>
                {decide.error && <ErrorNotice error={decide.error} />}
                <ActionGroup>
                    <Button
                        icon={CircleX}
                        variant="danger"
                        busy={decide.isPending && decide.variables === false}
                        disabled={decide.isPending}
                        onClick={() => void submit(false).catch(() => {})}
                    >
                        Reject
                    </Button>
                    {canApprove && (
                        <Button
                            icon={Check}
                            busy={decide.isPending && decide.variables === true}
                            disabled={decide.isPending}
                            onClick={() => void submit(true).catch(() => {})}
                        >
                            {approveLabel}
                        </Button>
                    )}
                </ActionGroup>
            </div>
        </section>
    );
}
