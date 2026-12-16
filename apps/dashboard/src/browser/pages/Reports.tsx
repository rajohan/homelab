import {
    Button,
    EmptyState,
    formatDateTimeParts,
    listContinuation,
    Notice,
    PageHeader,
    QueryStatus,
    ScrollList,
    SectionContent,
    useClock,
} from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Outlet, useParams } from "@tanstack/react-router";
import { Archive, CircleCheck, FileText, FilterX } from "lucide-react";
import { useDeferredValue, useState } from "react";
import * as v from "valibot";

import { operatorInbox } from "../features/mira/operatorInbox";
import { defaultFilters, reportLibrary } from "../features/reports/reportLibrary";
import { ReportRow } from "../features/reports/ReportRow";
import { ReportToolbar } from "../features/reports/ReportToolbar";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

const empty = {
    library: [FileText, "No reports yet"],
    issues: [CircleCheck, "No reports with run issues"],
    archive: [Archive, "No archived reports"],
} as const;

/** Browse saved reports by publication day, keeping the underlying library mounted during inspection.
 * @returns One virtualized, searchable collection with independent report and conversation links.
 */
export function Reports() {
    const detail = v.parse(
        v.optional(v.object({ reportId: v.string() })),
        useParams({ from: "/reports/$reportId", shouldThrow: false })
    );
    useLinkedDialogFocus(detail?.reportId, "report");
    const [filters, setFilters] = useState(defaultFilters);
    const { view, kind, source, outcome, range } = filters;
    const search = useDeferredValue(filters.search);
    const filtered =
        !!search.trim() ||
        kind !== "all" ||
        source !== "all" ||
        outcome !== "all" ||
        !!range;
    const query = useInfiniteQuery(reportLibrary({ ...filters, search }));
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    const linked = rows.some((report) => Boolean(report.conversationId));
    const inbox = useQuery({ ...operatorInbox, enabled: linked });
    const pending = new Set(
        inbox.isError ? [] : inbox.data?.map((item) => item.conversationId)
    );
    const today = useClock("day");
    const [Icon, message] = empty[view];
    return (
        <>
            <PageHeader icon={FileText} title="Reports" />
            <SectionContent label="Reports">
                <div className="@container/reports">
                    <ReportToolbar filters={filters} onChange={setFilters} />
                    <div className="space-y-3 p-4 empty:hidden sm:p-5">
                        {inbox.isError && linked && (
                            <Notice tone="warning">
                                Could not check for requests in linked chats.
                            </Notice>
                        )}
                        {!query.isFetchNextPageError && (
                            <QueryStatus query={query} label="Loading reports…" />
                        )}
                        {query.isSuccess && rows.length === 0 && (
                            <EmptyState
                                icon={filtered ? FileText : Icon}
                                message={filtered ? "No matching reports." : message}
                                action={
                                    filtered && (
                                        <Button
                                            icon={FilterX}
                                            variant="secondary"
                                            size="sm"
                                            onClick={() =>
                                                setFilters({ ...defaultFilters, view })
                                            }
                                        >
                                            Clear filters
                                        </Button>
                                    )
                                }
                            />
                        )}
                    </div>
                    <ScrollList
                        label="Report history"
                        rows={rows}
                        getKey={(report) => report.id}
                        triggerPrefix="report"
                        framed
                        className="rounded-none border-0 bg-transparent"
                        continuation={listContinuation(
                            query,
                            "Loading more reports…",
                            "next"
                        )}
                        renderItem={(report, index) => {
                            const previous = rows[index - 1];
                            const [day] = formatDateTimeParts(report.createdAt);
                            const firstOfDay =
                                !previous ||
                                formatDateTimeParts(previous.createdAt)[0] !== day;
                            return (
                                <ReportRow
                                    report={report}
                                    day={firstOfDay ? day : undefined}
                                    today={formatDateTimeParts(today)[0] === day}
                                    selected={detail?.reportId === report.id}
                                    pending={
                                        !!report.conversationId &&
                                        pending.has(report.conversationId)
                                    }
                                />
                            );
                        }}
                    />
                </div>
            </SectionContent>
            <Outlet />
        </>
    );
}
