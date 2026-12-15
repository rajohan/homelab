import { formatDateTime, formatDateTimeParts, OpenArrow } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { Clock3, Flag } from "lucide-react";

import type { AssignmentRow } from "./AssignmentItem";

/** Keep the local time range and the conversation link together beneath an open assignment.
 * @param props.row - Assignment with a start time and an optional finish time.
 * @returns The recorded times and a link to the specialist's conversation.
 */
export function AssignmentFooter({ row }: { readonly row: AssignmentRow }) {
    const [date, start] = formatDateTimeParts(row.createdAt);
    const end = row.finishedAt && formatDateTimeParts(row.finishedAt);
    const sameDay = end && date === end[0];
    return (
        <div className="flex flex-wrap items-center justify-between gap-x-2 p-1.5 text-xs text-primary-400 first:pt-0 @min-[24rem]/assignment:px-2">
            <div className="flex min-w-0 flex-[1_1_8rem] flex-wrap items-center gap-x-2 gap-y-1 py-1 tabular-nums">
                <span className="inline-flex items-center gap-1.5">
                    <Clock3 size={13} aria-hidden="true" />
                    {date}
                </span>
                <span className="inline-flex items-center gap-1 whitespace-nowrap">
                    <time dateTime={row.createdAt} title={formatDateTime(row.createdAt)}>
                        <span className="sr-only">Assigned </span>
                        {start}
                    </time>
                    {sameDay && row.finishedAt && (
                        <>
                            <span aria-hidden="true">–</span>
                            <time
                                dateTime={row.finishedAt}
                                title={formatDateTime(row.finishedAt)}
                            >
                                <span className="sr-only">Finished </span>
                                {end[1]}
                            </time>
                        </>
                    )}
                </span>
                {row.finishedAt && end && !sameDay && (
                    <time
                        className="inline-flex flex-wrap items-center gap-x-1.5"
                        dateTime={row.finishedAt}
                        title={formatDateTime(row.finishedAt)}
                    >
                        <span className="sr-only">Finished </span>
                        <span className="inline-flex items-center gap-1.5">
                            <Flag size={13} aria-hidden="true" />
                            {end[0]}
                        </span>
                        <span>{end[1]}</span>
                    </time>
                )}
            </div>
            <Link
                to="/mira/$conversationId"
                params={{ conversationId: row.conversationId }}
                aria-label={`Open chat for ${row.agent}’s assignment`}
                className="ml-auto inline-flex min-h-10 items-center justify-end gap-1 rounded-md text-sm font-medium text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
            >
                Open chat
                <OpenArrow />
            </Link>
        </div>
    );
}
