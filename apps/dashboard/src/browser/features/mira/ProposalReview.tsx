import type { MiraProposal } from "@homelab/contracts/mira";
import { ActionGroup, Button, ErrorNotice } from "@homelab/ui";
import { Check, X } from "lucide-react";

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
    target: "Host",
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
    const decide = useOperation((approve: boolean) =>
        api.mira.proposals.decide.mutate({
            id: proposal.id,
            inputHash: proposal.inputHash,
            approve,
        })
    );
    const submit = async (approve: boolean) => {
        await decide.mutateAsync(approve);
        onClose();
    };
    const legacyHostCommand = proposal.tool === "mira_homelab_command";
    const fields = Object.entries(proposal.input).filter(
        ([key]) => key !== "permissionEpoch"
    );
    return (
        <section aria-label="Review proposed change">
            <div className="space-y-4">
                <p className="text-sm text-primary-300">
                    {legacyHostCommand
                        ? "This saved shell command has no executor. Choose the corresponding operation in the dashboard."
                        : `Mira proposes to ${actions[proposal.tool] ?? "apply a product change"}. Review all fields below. Approval covers only these exact fields.`}
                </p>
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
                        icon={X}
                        variant="danger"
                        busy={decide.isPending && decide.variables === false}
                        disabled={decide.isPending}
                        onClick={() => void submit(false).catch(() => {})}
                    >
                        Reject
                    </Button>
                    {!legacyHostCommand && (
                        <Button
                            icon={Check}
                            busy={decide.isPending && decide.variables === true}
                            disabled={decide.isPending}
                            onClick={() => void submit(true).catch(() => {})}
                        >
                            Approve change
                        </Button>
                    )}
                </ActionGroup>
            </div>
        </section>
    );
}
