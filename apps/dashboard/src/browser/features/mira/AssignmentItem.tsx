import { Disclosure, DisclosureButton, DisclosurePanel } from "@headlessui/react";
import { buttonStyles, Markdown } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { Bot, ChevronDown, MessageSquare, UsersRound } from "lucide-react";

import type { api } from "../../api/client";
import { AgentRunStatus } from "./AgentRunStatus";

/** One assignment as the Assignments pane lists it. */
export type AssignmentRow = Awaited<
    ReturnType<typeof api.mira.agents.assignments.query>
>[number];

/** Show one delegated assignment with its answer and the work it delegated in turn.
 * @param props.row The assignment.
 * @param props.nested The pane's assignments, by the conversation that gave them.
 * @param props.modelNames Display names from the chat's shared model catalog.
 * @returns An expandable list item.
 */
export function AssignmentItem({
    row,
    nested,
    modelNames,
}: {
    readonly modelNames: ReadonlyMap<string, string>;
    readonly row: AssignmentRow;
    readonly nested: ReadonlyMap<string, readonly AssignmentRow[]>;
}) {
    const given = nested.get(row.conversationId) ?? [];
    const Icon = row.helper ? Bot : UsersRound;
    return (
        <Disclosure as="li" className="@container/assignment">
            <DisclosureButton className="group/assignment grid w-full cursor-pointer grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-2 gap-y-1 p-3 text-left hover:bg-primary-800 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 @min-[17rem]/assignment:grid-cols-[auto_minmax(0,1fr)_auto_auto]">
                <Icon size={16} aria-hidden="true" className="shrink-0 text-accent-300" />
                <span className="min-w-0 text-sm font-semibold wrap-anywhere text-primary-100">
                    {row.agent}
                </span>
                <span className="col-start-2 row-start-2 flex min-w-0 @min-[17rem]/assignment:col-start-3 @min-[17rem]/assignment:row-start-1">
                    <AgentRunStatus run={row} />
                </span>
                {(row.model || given.length > 0) && (
                    <span className="col-start-2 col-end-[-1] flex min-w-0 flex-wrap gap-x-3 gap-y-1 text-xs wrap-anywhere text-primary-400">
                        {row.model && (
                            <span>{modelNames.get(row.model) || row.model}</span>
                        )}
                        {given.length > 0 && (
                            <span>
                                {given.length}{" "}
                                {given.length === 1 ? "subtask" : "subtasks"}
                            </span>
                        )}
                    </span>
                )}
                <ChevronDown
                    size={15}
                    aria-hidden="true"
                    className="col-start-3 row-start-1 text-primary-400 group-data-open/assignment:rotate-180 @min-[17rem]/assignment:col-start-4"
                />
            </DisclosureButton>
            <DisclosurePanel className="space-y-3 border-t border-primary-700 bg-surface-panel p-2.5 @min-[24rem]/assignment:p-4">
                <div>
                    <p className="text-xs font-semibold text-primary-400">Assignment</p>
                    <p className="text-sm wrap-anywhere whitespace-pre-wrap text-primary-100">
                        {row.assignment}
                    </p>
                </div>
                {row.reply && (
                    <div>
                        <p className="text-xs font-semibold text-primary-400">Answer</p>
                        <Markdown externalImages="ask">{row.reply}</Markdown>
                    </div>
                )}
                {row.message && (
                    <p className="text-sm wrap-anywhere text-primary-300">
                        {row.message}
                    </p>
                )}
                <Link
                    to="/mira/$conversationId"
                    params={{ conversationId: row.conversationId }}
                    aria-label={`Open chat for ${row.agent}’s assignment`}
                    className={buttonStyles({
                        variant: "secondary",
                        size: "sm",
                        className: "max-w-full whitespace-normal",
                    })}
                >
                    <MessageSquare size={16} aria-hidden="true" className="shrink-0" />
                    Open chat
                </Link>
                {given.length > 0 && (
                    <div>
                        <p className="text-xs font-semibold text-primary-400">Subtasks</p>
                        <ul
                            aria-label={`Work ${row.agent} delegated`}
                            className="mt-1 divide-y divide-primary-700 overflow-hidden rounded-lg border border-primary-700 bg-surface-card"
                        >
                            {given.map((child) => (
                                <AssignmentItem
                                    key={child.conversationId}
                                    row={child}
                                    modelNames={modelNames}
                                    nested={nested}
                                />
                            ))}
                        </ul>
                    </div>
                )}
            </DisclosurePanel>
        </Disclosure>
    );
}
