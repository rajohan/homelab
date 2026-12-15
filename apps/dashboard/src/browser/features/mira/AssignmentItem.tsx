import type { MiraAgent } from "@homelab/contracts/mira";
import { ChevronDown, GitBranch } from "lucide-react";

import type { api } from "../../api/client";
import { AssignmentCard } from "./AssignmentCard";
import { AssignmentHistory } from "./AssignmentHistory";
import { FlowProgress } from "./FlowProgress";

/** One assignment as the Assignments pane lists it. */
export type AssignmentRow = Awaited<
    ReturnType<typeof api.mira.agents.assignments.query>
>["rows"][number];

/** Show one delegated assignment with its answer and the work it delegated in turn.
 * @param props.source - Parent names when the list is filtered across branches.
 * @param props.conversationId - The root conversation whose assignment tree is open.
 * @param props.agents - The specialist profiles already loaded by the chat.
 * @param props.row The assignment.
 * @param props.nested The pane's assignments, by the conversation that gave them.
 * @param props.modelNames Display names from the chat's shared model catalog.
 * @returns An expandable list item.
 */
export function AssignmentItem({
    row,
    source,
    conversationId,
    onDiscuss,
    nested,
    modelNames,
    agents,
}: {
    readonly source?: string;
    readonly onDiscuss?: ((id: string) => void) | undefined;
    readonly conversationId: string;
    readonly agents: readonly MiraAgent[] | undefined;
    readonly modelNames: ReadonlyMap<string, string>;
    readonly row: AssignmentRow;
    readonly nested: ReadonlyMap<string, readonly AssignmentRow[]>;
}) {
    const given = nested.get(row.conversationId) ?? [];
    const requestedBy = given[0]?.requestedBy ?? row.agent;
    const sameSource = given.every(
        (child) => (child.requestedBy ?? row.agent) === requestedBy
    );

    return (
        <li
            className="assignment min-w-0"
            data-active={(row.state === "running" && !row.cancelRequested) || undefined}
        >
            {source && (
                <p className="mb-1.5 flex items-center gap-1.5 px-1 text-xs wrap-anywhere text-primary-400">
                    <GitBranch size={13} className="shrink-0" aria-hidden="true" />
                    <span>
                        <span className="sr-only">Delegated by </span>
                        {source}
                    </span>
                </p>
            )}
            {row.flow ? (
                <FlowProgress
                    flow={row.flow}
                    agents={agents}
                    conversationId={conversationId}
                    onDiscuss={onDiscuss}
                >
                    {row.earlierAttempts > 0 && (
                        <AssignmentHistory
                            row={row}
                            agents={agents}
                            modelNames={modelNames}
                            conversationId={conversationId}
                        />
                    )}
                </FlowProgress>
            ) : (
                <AssignmentCard
                    conversationId={conversationId}
                    row={row}
                    agents={agents}
                    modelNames={modelNames}
                />
            )}
            {given.length > 0 && (
                <details open className="assignment-branch">
                    <summary className="flex min-h-11 w-fit max-w-full cursor-pointer list-none items-center gap-2 rounded-md px-2 text-xs font-medium text-primary-300 hover:text-primary-50 focus-visible:outline-2 focus-visible:outline-accent-300 [&::-webkit-details-marker]:hidden">
                        <GitBranch size={14} className="shrink-0" aria-hidden="true" />
                        <span className="min-w-0 wrap-anywhere">
                            {given.length} {given.length === 1 ? "subtask" : "subtasks"}
                            {sameSource && " from " + requestedBy}
                        </span>
                        <ChevronDown
                            size={14}
                            aria-hidden="true"
                            className="shrink-0 motion-safe:transition-transform"
                        />
                    </summary>
                    <ul
                        aria-label={
                            sameSource
                                ? `Subtasks from ${requestedBy}`
                                : `Subtasks for ${row.agent}`
                        }
                        className="grid min-w-0 gap-2"
                    >
                        {given.map((child) => (
                            <AssignmentItem
                                key={child.conversationId}
                                conversationId={conversationId}
                                row={child}
                                source={
                                    sameSource ? "" : (child.requestedBy ?? row.agent)
                                }
                                modelNames={modelNames}
                                nested={nested}
                                agents={agents}
                            />
                        ))}
                    </ul>
                </details>
            )}
        </li>
    );
}
