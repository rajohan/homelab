import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { OpenArrow, Timestamp } from "@homelab/ui";
import { skipToken, useQuery } from "@tanstack/react-query";
import { Archive, Bot, ListTodo } from "lucide-react";

import { api } from "../../api/client";
import { RelatedLink } from "../../layout/RelatedLink";
import { reportKind, reportSources } from "./reportLibrary";

const related =
    "inline-flex min-h-10 min-w-0 items-center justify-center gap-2 rounded-lg border border-primary-700 bg-surface-card px-3 text-xs font-medium text-primary-200 hover:bg-primary-800 hover:text-primary-50 focus-visible:outline-2 focus-visible:outline-accent-300";

/** Preserve the report while inspecting its run or the current, authorized task.
 * @param props - Saved snapshot and its optional origin links.
 * @returns Publication metadata and the available related records.
 */
export function ReportContext({
    report,
}: {
    readonly report: ToolContracts["mira_reports_read"]["output"];
}) {
    const id = report.taskId;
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
            {(report.runId || id) && (
                <div className="flex flex-wrap items-center gap-2">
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
                    {id &&
                        (task.data && !task.isError ? (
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
                                {task.isPending ? "Checking task…" : "Task unavailable"}
                            </span>
                        ))}
                </div>
            )}
        </div>
    );
}
