import { Disclosure, DisclosureButton, DisclosurePanel } from "@headlessui/react";
import { Badge, buttonStyles, Markdown } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { Bot, ChevronDown, MessageSquare, UsersRound } from "lucide-react";

import type { api } from "../../api/client";
import { miraStatusTone } from "./statusTone";
import { useChatModels } from "./useChatModels";

/** One assignment as the Assignments pane lists it. */
export type AssignmentRow = Awaited<
    ReturnType<typeof api.mira.agents.assignments.query>
>[number];

/** Show one delegated assignment with its answer and the work it delegated in turn.
 * @param props.row The assignment.
 * @param props.nested The pane's assignments, by the conversation that gave them.
 * @returns An expandable list item.
 */
export function AssignmentItem({
    row,
    nested,
}: {
    readonly row: AssignmentRow;
    readonly nested: ReadonlyMap<string, readonly AssignmentRow[]>;
}) {
    const given = nested.get(row.conversationId) ?? [];
    const Icon = row.helper ? Bot : UsersRound;
    // The model by the name the model pickers give it.
    const model = useChatModels().data?.models.find((entry) => entry.model === row.model);
    return (
        <Disclosure as="li">
            <DisclosureButton className="group flex w-full cursor-pointer items-center gap-2.5 p-3 text-left hover:bg-primary-800 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300">
                <Icon size={16} aria-hidden="true" className="shrink-0 text-accent-300" />
                <span className="min-w-0 flex-1 wrap-anywhere">
                    <span className="text-sm font-semibold text-primary-100">
                        {row.agent}
                    </span>
                    {row.model && (
                        <span className="ml-2 text-xs text-primary-400">
                            {model?.displayName || row.model}
                        </span>
                    )}
                    {given.length > 0 && (
                        <span className="ml-2 text-xs text-primary-400">
                            {given.length === 1
                                ? "1 delegated in turn"
                                : `${given.length} delegated in turn`}
                        </span>
                    )}
                </span>
                <Badge tone={miraStatusTone(row.state)}>
                    {row.state.replaceAll("_", " ")}
                </Badge>
                <ChevronDown
                    size={15}
                    aria-hidden="true"
                    className="shrink-0 text-primary-400 group-data-open:rotate-180"
                />
            </DisclosureButton>
            <DisclosurePanel className="space-y-3 border-t border-primary-700 bg-surface-panel px-4 py-3">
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
                {row.message && <p className="text-sm text-primary-300">{row.message}</p>}
                <Link
                    to="/mira/$conversationId"
                    params={{ conversationId: row.conversationId }}
                    className={buttonStyles({ variant: "secondary", size: "sm" })}
                >
                    <MessageSquare size={16} aria-hidden="true" className="shrink-0" />
                    Open its conversation
                </Link>
                {given.length > 0 && (
                    <div>
                        <p className="text-xs font-semibold text-primary-400">
                            Delegated in turn
                        </p>
                        <ul
                            aria-label={`Work ${row.agent} delegated`}
                            className="mt-1 divide-y divide-primary-700 overflow-hidden rounded-lg border border-primary-700 bg-surface-card"
                        >
                            {given.map((child) => (
                                <AssignmentItem
                                    key={child.conversationId}
                                    row={child}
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
