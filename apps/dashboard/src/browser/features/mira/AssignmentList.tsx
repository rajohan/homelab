import { Disclosure, DisclosureButton, DisclosurePanel } from "@headlessui/react";
import { Badge, ErrorNotice, Markdown } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ChevronDown, UsersRound } from "lucide-react";

import { api } from "../../api/client";
import { miraStatusTone } from "./statusTone";

/** Show what the conversation's runs delegated to specialist agents and what they answered.
 * @returns An expandable list, or nothing when no assignment was delegated.
 */
export function AssignmentList({
    conversationId,
    active,
}: {
    readonly conversationId: string;
    readonly active: boolean;
}) {
    const query = useQuery({
        // The key follows the run's activity, so the list is read once more when it ends.
        queryKey: ["operations", "mira", "assignments", conversationId, active],
        queryFn: ({ signal }) =>
            api.mira.agents.assignments.query({ id: conversationId }, { signal }),
        refetchInterval: active ? 3000 : false,
    });
    if (query.error) return <ErrorNotice error={query.error} />;
    if (!query.data?.length) return null;
    return (
        <ul
            aria-label="Assignments delegated to agents"
            className="mb-3 divide-y divide-primary-700 overflow-hidden rounded-lg border border-primary-700 bg-surface-card"
        >
            {query.data.map((row) => (
                <Disclosure key={row.conversationId} as="li">
                    <DisclosureButton className="group flex w-full cursor-pointer items-center gap-2.5 p-3 text-left hover:bg-primary-800 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300">
                        <UsersRound
                            size={16}
                            aria-hidden="true"
                            className="shrink-0 text-accent-300"
                        />
                        <span className="min-w-0 flex-1 text-sm font-semibold wrap-anywhere text-primary-100">
                            {row.agent}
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
                            <p className="text-xs font-semibold text-primary-400">
                                Assignment
                            </p>
                            <p className="text-sm wrap-anywhere whitespace-pre-wrap text-primary-100">
                                {row.assignment}
                            </p>
                        </div>
                        {row.reply && (
                            <div>
                                <p className="text-xs font-semibold text-primary-400">
                                    Answer
                                </p>
                                <Markdown externalImages="ask">{row.reply}</Markdown>
                            </div>
                        )}
                        {row.message && (
                            <p className="text-sm text-primary-300">{row.message}</p>
                        )}
                    </DisclosurePanel>
                </Disclosure>
            ))}
        </ul>
    );
}
