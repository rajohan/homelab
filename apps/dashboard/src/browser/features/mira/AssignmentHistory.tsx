import type { MiraAgent } from "@homelab/contracts/mira";
import { InfiniteScrollTrigger, listContinuation, QueryStatus } from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { ChevronDown } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { AssignmentCard } from "./AssignmentCard";
import type { AssignmentRow } from "./AssignmentItem";

/** Read superseded attempts only as the operator browses them.
 * @param props - The flow's board row, conversation and specialist directory.
 * @returns A disclosure with pages of actual earlier attempts.
 */
export function AssignmentHistory({
    row,
    agents,
    modelNames,
    conversationId,
}: {
    readonly row: AssignmentRow;
    readonly agents: readonly MiraAgent[] | undefined;
    readonly modelNames: ReadonlyMap<string, string>;
    readonly conversationId: string;
}) {
    const [open, setOpen] = useState(false);
    const history = row.conversationId;
    const query = useInfiniteQuery({
        queryKey: [
            "operations",
            "mira",
            "earlier-attempts",
            conversationId,
            history,
            row.earlierAttempts,
        ],
        enabled: open,
        initialPageParam: undefined as string | undefined,
        queryFn: ({ signal, pageParam }) =>
            api.mira.agents.assignments.query(
                { id: conversationId, history, before: pageParam },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        staleTime: Infinity,
    });
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    return (
        <details
            className="group/history min-w-0"
            onToggle={(e) => setOpen(e.currentTarget.open)}
        >
            <summary className="inline-flex min-h-10 cursor-pointer items-center gap-1.5 rounded text-xs font-medium text-primary-300 hover:text-primary-50 focus-visible:outline-2 focus-visible:outline-accent-300">
                <ChevronDown
                    aria-hidden="true"
                    size={14}
                    className="-rotate-90 group-open/history:rotate-0 motion-safe:transition-transform"
                />
                Earlier attempts · {row.earlierAttempts}
            </summary>
            {open && (
                <>
                    {!query.isFetchNextPageError && (
                        <QueryStatus query={query} label="Loading attempts…" />
                    )}
                    <ul className="grid min-w-0 gap-2">
                        {rows.map((child) => (
                            <li key={child.conversationId} className="assignment min-w-0">
                                <AssignmentCard
                                    previous
                                    conversationId={conversationId}
                                    row={child}
                                    modelNames={modelNames}
                                    agents={agents}
                                />
                            </li>
                        ))}
                    </ul>
                    <InfiniteScrollTrigger
                        itemCount={rows.length}
                        {...listContinuation(query, "Loading earlier attempts…", "next")}
                    />
                </>
            )}
        </details>
    );
}
