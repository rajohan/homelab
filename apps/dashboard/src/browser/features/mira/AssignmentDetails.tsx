import { EmptyState, Markdown, Notice, QueryStatus } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { CornerDownRight } from "lucide-react";

import { api } from "../../api/client";
import { AssignmentFooter } from "./AssignmentFooter";
import type { AssignmentRow } from "./AssignmentItem";
import { RunPlan } from "./RunPlan";
import { miraStatusTone } from "./statusTone";

/** Show the same work record in a separate assignment or in its workflow step.
 * @param props - The exact work attempt and whether its request still needs to be shown.
 * @returns Plan, reported result and a link to this attempt's chat.
 */
export function AssignmentDetails({
    conversationId,
    attempt,
    existing,
    request = false,
    embedded = false,
}: {
    readonly conversationId: string;
    readonly attempt: string;
    readonly existing?: AssignmentRow | undefined;
    readonly request?: boolean;
    readonly embedded?: boolean;
}) {
    const query = useQuery({
        queryKey: ["operations", "mira", "assignment-attempt", conversationId, attempt],
        queryFn: ({ signal }) =>
            api.mira.agents.assignments.query(
                { id: conversationId, attempt },
                { signal }
            ),
        enabled: !existing,
        refetchInterval: (current) => {
            const state = current.state.data?.rows[0]?.state;
            return state === "running" || state === "queued" ? 3000 : false;
        },
    });
    const row = existing ?? query.data?.rows[0];
    const status = !existing && <QueryStatus query={query} label="Loading assignment…" />;
    if (!row)
        return query.isSuccess ? (
            <EmptyState message="This assignment is no longer available." />
        ) : (
            status
        );
    const tone = miraStatusTone(row.state);
    return (
        <div
            className={
                "assignment-detail min-w-0 px-2 pt-2 @min-[24rem]/assignment:px-3 @min-[24rem]/assignment:pt-3 " +
                (embedded ? "" : "border-t border-white/8")
            }
        >
            {status}
            {request && row.assignment && (
                <p className="mb-2 text-sm leading-relaxed wrap-anywhere whitespace-pre-wrap text-primary-200">
                    {row.assignment}
                </p>
            )}
            <RunPlan
                steps={row.plan}
                change={row.planChange}
                since={row.stepStartedAt}
                live={row.state === "running" && !row.cancelRequested && !query.isError}
            />
            {row.reply && (
                <div className="space-y-1.5 rounded-xl border border-white/5 bg-white/4 p-3 @min-[24rem]/assignment:p-4 [&_.markdown-content]:text-sm [&_.markdown-content]:leading-relaxed">
                    <p className="flex items-center gap-2 text-xs font-medium text-accent-300">
                        <CornerDownRight size={14} aria-hidden="true" />
                        Reply
                    </p>
                    <Markdown externalImages="ask">{row.reply}</Markdown>
                </div>
            )}
            {row.message && (
                <div className="not-first:mt-2">
                    <Notice tone={tone === "info" ? "neutral" : tone} urgent={false}>
                        {row.message}
                    </Notice>
                </div>
            )}
            <AssignmentFooter row={row} />
        </div>
    );
}
