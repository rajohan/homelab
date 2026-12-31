import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { buttonStyles, OpenArrow, Timestamp } from "@homelab/ui";
import { skipToken, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Archive, Bot, ListTodo, MessageSquare } from "lucide-react";

import { api } from "../../api/client";
import { RelatedLink } from "../../layout/RelatedLink";
import { reportKind, reportSources } from "./reportLibrary";

const related =
    "inline-flex min-h-11 min-w-0 items-center sm:min-h-10 justify-center @max-[20rem]/inspector:grow gap-2 rounded-lg border border-primary-700 bg-surface-card px-3 text-xs font-medium text-primary-200 hover:bg-primary-800 hover:text-primary-50 focus-visible:outline-2 focus-visible:outline-accent-300";

/** Preserve the report while inspecting its run or the current, authorized task.
 * @param props - Saved snapshot and whether its linked chat has a pending request.
 * @returns Publication metadata and the available related records.
 */
export function ReportContext({
    report,
    pending,
}: {
    readonly pending: boolean;
    readonly report: ToolContracts["mira_reports_read"]["output"];
}) {
    const id = report.taskId;
    const linkedTask = id || report.taskUnavailable;
    const review = pending && report.conversationId;
    const task = useQuery({
        queryKey: ["operations", "mira", "task", id, "detail"],
        queryFn: id
            ? ({ signal }) => api.mira.tasks.read.query({ id }, { signal })
            : skipToken,
        retry: false,
    });
    return (
        <div className="space-y-3 text-xs text-primary-400">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1.5">
                <span className="text-primary-200">{reportKind(report.kind).label}</span>
                <span aria-hidden="true">·</span>
                <span>{reportSources[report.source]}</span>
                <Timestamp className="ms-auto" value={report.createdAt} />
            </div>
            {report.archivedAt && (
                <div className="flex flex-wrap items-center gap-2">
                    <Archive size={14} aria-hidden="true" />
                    Archived
                    <Timestamp className="ms-auto" value={report.archivedAt} />
                </div>
            )}
            {(report.runId || linkedTask || review) && (
                <div className="flex flex-wrap items-stretch gap-2">
                    {report.runId && (
                        <RelatedLink
                            className={related}
                            detail={{ kind: "agent", id: report.runId }}
                        >
                            <Bot size={16} aria-hidden="true" />
                            Agent run
                            <OpenArrow />
                        </RelatedLink>
                    )}
                    {linkedTask &&
                        (id && task.data && !task.isError ? (
                            <RelatedLink
                                className={related}
                                title={task.data.title}
                                detail={{ kind: "task", id: task.data.number }}
                            >
                                <ListTodo size={16} aria-hidden="true" />
                                Task {"#" + task.data.number}
                                <OpenArrow />
                            </RelatedLink>
                        ) : (
                            <span>
                                {id && task.isPending
                                    ? "Checking task…"
                                    : "Task unavailable"}
                            </span>
                        ))}
                    {review && (
                        <Link
                            to="/mira/$conversationId"
                            params={{ conversationId: review }}
                            className={buttonStyles({
                                className:
                                    "max-w-full whitespace-normal @max-[26rem]/inspector:grow",
                            })}
                        >
                            <MessageSquare
                                size={16}
                                className="shrink-0"
                                aria-hidden="true"
                            />
                            <span>
                                Review request
                                <span className="@max-[26rem]/inspector:sr-only">
                                    {" "}
                                    in linked chat
                                </span>
                            </span>
                        </Link>
                    )}
                </div>
            )}
        </div>
    );
}
