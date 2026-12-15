import type { MiraAgent } from "@homelab/contracts/mira";
import { Timestamp } from "@homelab/ui";
import { Bot, ChevronDown, UsersRound } from "lucide-react";
import { useState } from "react";

import { namedAgent } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
import { AgentRunStatus } from "./AgentRunStatus";
import { AssignmentDetails } from "./AssignmentDetails";
import type { AssignmentRow } from "./AssignmentItem";

/** Show one specialist's work with its last plan, reply, timing and chat link.
 * @param props - One work attempt and the profiles available to this chat.
 * @returns A disclosure for a stand-alone assignment or a flow's work history.
 */
export function AssignmentCard({
    row,
    conversationId,
    previous = false,
    modelNames,
    agents,
}: {
    readonly row: AssignmentRow;
    readonly conversationId: string;
    readonly previous?: boolean;
    readonly modelNames: ReadonlyMap<string, string>;
    readonly agents: readonly MiraAgent[] | undefined;
}) {
    const [open, setOpen] = useState(false);
    const profile = row.helper ? undefined : namedAgent(row.agent, agents);
    const Icon = row.helper ? Bot : UsersRound;
    return (
        <div className="@container/assignment overflow-clip rounded-2xl border border-white/10 bg-surface-card has-[>button:focus-visible]:outline-2 has-[>button:focus-visible]:outline-accent-300">
            <button
                type="button"
                aria-expanded={open}
                onClick={() => setOpen(!open)}
                className="group/assignment grid w-full cursor-pointer grid-cols-[auto_minmax(0,1fr)_auto] items-start gap-x-2.5 gap-y-1.5 p-3 text-left transition-colors hover:bg-white/4 focus-visible:outline-none motion-reduce:transition-none @min-[17rem]/assignment:grid-cols-[auto_minmax(0,1fr)_auto_auto]"
            >
                {profile ? (
                    <AgentPicture agent={profile} size="md" />
                ) : (
                    <span className="grid size-7 shrink-0 place-items-center rounded-lg bg-primary-600 text-white">
                        <Icon size={16} aria-hidden="true" />
                    </span>
                )}
                <span className="min-w-0 pt-1 text-sm font-semibold wrap-anywhere text-primary-50">
                    {row.agent}
                </span>
                <span className="col-start-2 row-start-2 flex min-w-0 @min-[17rem]/assignment:col-start-3 @min-[17rem]/assignment:row-start-1 @min-[17rem]/assignment:pt-0.5">
                    <AgentRunStatus run={row} />
                </span>
                <ChevronDown
                    size={15}
                    aria-hidden="true"
                    className="col-start-3 row-start-1 mt-1.5 text-primary-400 transition-transform group-aria-expanded/assignment:rotate-180 motion-reduce:transition-none @min-[17rem]/assignment:col-start-4"
                />
                {(!previous || !open) && (
                    <span className="col-start-1 col-end-[-1] line-clamp-2 text-sm text-pretty wrap-anywhere text-primary-300 group-aria-expanded/assignment:line-clamp-none group-aria-expanded/assignment:whitespace-pre-wrap @min-[17rem]/assignment:col-start-2">
                        {previous
                            ? (row.message || row.reply || row.assignment)
                                  .slice(0, 360)
                                  .replace(/^#{1,6} +/, "")
                            : row.assignment}
                    </span>
                )}
                {(row.model || previous) && (
                    <span className="col-start-1 col-end-[-1] flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-1 text-xs wrap-anywhere text-primary-400 @min-[17rem]/assignment:col-start-2">
                        {previous && <Timestamp value={row.createdAt} />}
                        {row.model && (
                            <span>{modelNames.get(row.model) || row.model}</span>
                        )}
                    </span>
                )}
            </button>
            {open && (
                <AssignmentDetails
                    conversationId={conversationId}
                    attempt={row.conversationId}
                    existing={previous ? row : undefined}
                    request={previous}
                />
            )}
        </div>
    );
}
