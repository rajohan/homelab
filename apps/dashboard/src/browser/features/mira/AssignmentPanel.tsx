import type { MiraModel } from "@homelab/contracts/mira";
import { EmptyState, ErrorNotice, LoadingState } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { AssignmentItem, type AssignmentRow } from "./AssignmentItem";

const working = (row: AssignmentRow) => row.state === "queued" || row.state === "running";

/** Show the work a conversation delegated to agents and helpers, with the work that work
 * delegated in turn, while it runs and after.
 * @param props.conversationId The conversation that delegated the work.
 * @param props.active Whether the conversation has a turn under way.
 * @param props.runId The latest turn, including turns completed between reads.
 * @param props.models The parent chat's current catalog.
 * @returns The content of the Assignments pane.
 */
export function AssignmentPanel({
    conversationId,
    active,
    runId,
    models,
}: {
    readonly runId: string | undefined;
    readonly models: readonly MiraModel[];
    readonly conversationId: string;
    readonly active: boolean;
}) {
    const query = useQuery({
        queryKey: ["operations", "mira", "assignments", conversationId],
        queryFn: async ({ signal }) => ({
            rows: await api.mira.agents.assignments.query(
                { id: conversationId },
                { signal }
            ),
            runId,
            active,
        }),
        // Keep disclosures mounted across turns and read once more after a turn ends.
        refetchInterval: (current) => {
            const observed = current.state.data;
            if (observed && (observed.runId !== runId || observed.active !== active))
                return 1000;
            return active || observed?.rows.some(working) ? 3000 : false;
        },
    });
    const modelNames = new Map(models.map((model) => [model.model, model.displayName]));
    const nested = new Map<string, AssignmentRow[]>();
    for (const row of query.data?.rows ?? []) {
        nested.set(row.askedIn, [...(nested.get(row.askedIn) ?? []), row]);
    }
    const given = nested.get(conversationId) ?? [];
    return (
        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-3 sm:p-4">
            {query.isPending && <LoadingState label="Loading delegated work…" />}
            {query.error && <ErrorNotice error={query.error} />}
            {query.isSuccess && given.length === 0 && (
                <EmptyState message="Nothing delegated in this conversation yet." />
            )}
            {given.length > 0 && (
                <ul
                    aria-label="Work delegated from this conversation"
                    className="divide-y divide-primary-700 overflow-hidden rounded-lg border border-primary-700 bg-surface-card"
                >
                    {given.map((row) => (
                        <AssignmentItem
                            key={row.conversationId}
                            row={row}
                            modelNames={modelNames}
                            nested={nested}
                        />
                    ))}
                </ul>
            )}
        </div>
    );
}
