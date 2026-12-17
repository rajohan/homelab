import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Badge,
    Button,
    buttonStyles,
    ConfirmDialog,
    EmptyState,
    ErrorNotice,
    Inspector,
    Markdown,
    Notice,
    QueryStatus,
    RecordActions,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Archive, ArchiveRestore, FileX2, MessageSquare } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { ReportContext } from "../reports/ReportContext";
import { reportKind } from "../reports/reportLibrary";
import { operatorInbox } from "./operatorInbox";
import { reportOutcomes } from "./reportOutcomes";
import { miraStatusTone } from "./statusTone";

/**
 * Resolve a stable report link and preserve a clear tombstone when content was removed.
 * @returns A scrollable report view with execution links and lifecycle controls.
 */
export function ReportDetail({
    id,
    onClose,
}: {
    readonly id: string;
    readonly onClose: () => void;
}) {
    const [deleting, setDeleting] = useState<{
        id: string;
        version: number;
        title: string;
    }>();
    const query = useQuery({
        queryKey: ["operations", "mira", "report", id],
        queryFn: ({ signal }) => api.mira.reports.read.query({ id }, { signal }),
    });
    const report = query.data;
    const inbox = useQuery({
        ...operatorInbox,
        enabled: Boolean(report?.conversationId && !report.deleted),
    });
    const pending =
        !inbox.isError &&
        !report?.deleted &&
        inbox.data?.some((item) => item.conversationId === report?.conversationId);
    const change = useOperation(
        (input: ToolContracts["mira_reports_change"]["input"], signal) =>
            api.mira.reports.change.mutate(input, { signal })
    );
    const changed =
        deleting &&
        (query.isError ||
            report?.id !== deleting.id ||
            report.version !== deleting.version ||
            report.deleted);
    return (
        <Inspector
            compactTitle="Report"
            icon={reportKind(report?.kind ?? "other").icon}
            footer={
                report &&
                (!report.deleted || report.conversationId) && (
                    <RecordActions
                        deleteLabel="Delete report"
                        onDelete={
                            report.deleted
                                ? undefined
                                : () =>
                                      setDeleting({
                                          id,
                                          version: report.version,
                                          title: report.title,
                                      })
                        }
                        deleteDisabled={change.isPending || query.isError}
                    >
                        {!report.deleted && (
                            <Button
                                variant={report.conversationId ? "secondary" : "primary"}
                                icon={report.archivedAt ? ArchiveRestore : Archive}
                                busy={change.isPending}
                                disabled={query.isError}
                                onClick={() =>
                                    change.mutate({
                                        id,
                                        version: report.version,
                                        action: report.archivedAt ? "restore" : "archive",
                                    })
                                }
                            >
                                {report.archivedAt ? "Restore" : "Archive"}
                            </Button>
                        )}
                        {!pending && report.conversationId && (
                            <Link
                                to="/mira/$conversationId"
                                params={{ conversationId: report.conversationId }}
                                className={buttonStyles({
                                    variant: "primary",
                                })}
                            >
                                <MessageSquare
                                    size={16}
                                    aria-hidden="true"
                                    className="shrink-0"
                                />
                                <span className="@max-[18rem]/record:sr-only">
                                    Open chat
                                </span>
                            </Link>
                        )}
                    </RecordActions>
                )
            }
            title={report?.title ?? "Report"}
            onClose={onClose}
            titleAccessory={
                report?.outcome && (
                    <Badge tone={miraStatusTone(report.outcome)}>
                        {reportOutcomes[report.outcome]}
                    </Badge>
                )
            }
        >
            <QueryStatus query={query} label="Loading report…" />
            {!deleting && change.error && <ErrorNotice error={change.error} />}
            {report && (
                <div className="space-y-4">
                    <ReportContext report={report} />
                    {report.conversationId && !report.deleted && inbox.isError && (
                        <Notice tone="warning">
                            Could not check for requests in the linked chat.
                        </Notice>
                    )}
                    {pending && report.conversationId && (
                        <Link
                            to="/mira/$conversationId"
                            params={{ conversationId: report.conversationId }}
                            className={buttonStyles({
                                variant: "primary",
                                className: "max-w-full whitespace-normal",
                            })}
                        >
                            <MessageSquare size={16} aria-hidden="true" />
                            Review request in linked chat
                        </Link>
                    )}
                    {report.deleted ? (
                        <EmptyState
                            icon={FileX2}
                            message="This report has been deleted."
                        />
                    ) : (
                        <div className="min-w-0 border-t border-primary-700 pt-4">
                            <Markdown externalImages="ask">{report.markdown}</Markdown>
                        </div>
                    )}
                </div>
            )}
            {deleting && (
                <ConfirmDialog
                    title="Delete report"
                    description="Remove report content. Its link and execution audit remain available."
                    confirmLabel="Delete report"
                    confirmDisabled={Boolean(changed)}
                    onClose={() => {
                        change.reset();
                        setDeleting(undefined);
                    }}
                    onConfirm={async () => {
                        if (changed) return;
                        await change.mutateAsync({
                            id: deleting.id,
                            version: deleting.version,
                            action: "delete",
                        });
                        setDeleting(undefined);
                    }}
                >
                    <p className="text-sm font-semibold wrap-anywhere">
                        {deleting.title}
                    </p>
                    {changed && (
                        <Notice tone="warning">
                            {query.isError
                                ? "Unable to verify this report. Cancel and try again."
                                : "This report changed. Cancel and review it again."}
                        </Notice>
                    )}
                </ConfirmDialog>
            )}
        </Inspector>
    );
}
