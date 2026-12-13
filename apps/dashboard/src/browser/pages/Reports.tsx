import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { reportPreviews } from "@homelab/markdown/preview";
import {
    Badge,
    Button,
    DatePicker,
    EmptyState,
    EventTimeline,
    FilterBar,
    InfiniteScrollTrigger,
    LoadingState,
    Notice,
    PageHeader,
    SearchInput,
    SectionContent,
    SectionPanel,
    Select,
    Switch,
} from "@homelab/ui";
import { type InfiniteData, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link, Outlet, useParams } from "@tanstack/react-router";
import {
    ArrowUpRight,
    FileText,
    FilterX,
    History,
    MessageCircleQuestion,
} from "lucide-react";
import { useState } from "react";
import * as v from "valibot";

import { api } from "../api/client";
import { operatorInbox } from "../features/mira/operatorInbox";
import { outcomeOptions, reportOutcomes } from "../features/mira/reportOutcomes";
import { miraStatusTone } from "../features/mira/statusTone";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

type ReportFilter = ToolContracts["mira_reports_list"]["input"];

/**
 * Browse immutable report snapshots with source, outcome, type and date filters.
 * @returns Searchable report history with stable detail links and bounded pagination.
 */
export function Reports() {
    const detail = v.parse(
        v.optional(v.object({ reportId: v.string() })),
        useParams({ from: "/reports/$reportId", shouldThrow: false })
    );
    useLinkedDialogFocus(detail?.reportId, "report");
    const [search, setSearch] = useState("");
    const [kind, setKind] = useState<NonNullable<ReportFilter["kind"]> | "all">("all");
    const [source, setSource] = useState<NonNullable<ReportFilter["source"]> | "all">(
        "all"
    );
    const [outcome, setOutcome] = useState<NonNullable<ReportFilter["outcome"]> | "all">(
        "all"
    );
    const [archived, setArchived] = useState(false);
    const [dated, setDated] = useState(false);
    const [from, setFrom] = useState(() => new Date(Date.now() - 7 * 86_400_000));
    const [until, setUntil] = useState(() => new Date());
    const activeFilters = [
        kind !== "all",
        source !== "all",
        outcome !== "all",
        archived,
        dated,
    ].filter(Boolean).length;
    function clearFilters() {
        setSearch("");
        setKind("all");
        setSource("all");
        setOutcome("all");
        setArchived(false);
        setDated(false);
    }
    const filter = {
        search,
        archived,
        ...(kind === "all" ? {} : { kind }),
        ...(source === "all" ? {} : { source }),
        ...(outcome === "all" ? {} : { outcome }),
        ...(dated
            ? {
                  from: new Date(
                      from.getFullYear(),
                      from.getMonth(),
                      from.getDate()
                  ).toISOString(),
                  until: new Date(
                      until.getFullYear(),
                      until.getMonth(),
                      until.getDate() + 1
                  ).toISOString(),
              }
            : {}),
    };
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "reports", "history", filter],
        initialPageParam: undefined as string | undefined,
        queryFn: async ({ client, queryKey, pageParam, signal }) => {
            const page = await api.mira.reports.list.query(
                { ...filter, ...(pageParam ? { before: pageParam } : {}) },
                { signal }
            );
            signal.throwIfAborted();
            const prior =
                client.getQueryData<InfiniteData<ReturnType<typeof reportPreviews>>>(
                    queryKey
                );
            return reportPreviews(
                page,
                prior?.pages[prior.pageParams.indexOf(pageParam)]?.rows
            );
        },
        getNextPageParam: (page) => page.nextCursor ?? undefined,
    });
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    const linked = rows.some((report) => Boolean(report.conversationId));
    const inbox = useQuery({
        ...operatorInbox,
        enabled: linked,
    });
    const pending = new Set(
        inbox.isError ? [] : inbox.data?.map((item) => item.conversationId)
    );
    return (
        <>
            <PageHeader icon={FileText} title="Reports" />
            <SectionContent label="Reports">
                <SectionPanel icon={History} title="Report history">
                    <FilterBar
                        activeFilters={activeFilters}
                        search={
                            <SearchInput
                                label="Search reports"
                                placeholder="Search…"
                                value={search}
                                onChange={setSearch}
                                maxLength={160}
                            />
                        }
                    >
                        <div className="grid gap-3 sm:grid-cols-3">
                            <Select
                                label="Report type"
                                value={kind}
                                onChange={setKind}
                                options={[
                                    { value: "all", label: "All types" },
                                    { value: "brief", label: "Brief" },
                                    { value: "summary", label: "Summary" },
                                    { value: "improvement", label: "Improvement" },
                                    { value: "task", label: "Task" },
                                    { value: "other", label: "Other" },
                                ]}
                            />
                            <Select
                                label="Report source"
                                value={source}
                                onChange={setSource}
                                options={[
                                    { value: "all", label: "All sources" },
                                    { value: "manual", label: "Written manually" },
                                    { value: "chat", label: "Conversation" },
                                    { value: "automation", label: "Automation" },
                                ]}
                            />
                            <Select
                                label="Execution outcome"
                                value={outcome}
                                onChange={setOutcome}
                                options={[
                                    { value: "all", label: "All outcomes" },
                                    ...outcomeOptions,
                                ]}
                            />
                        </div>
                        <div className="flex flex-col gap-4 sm:flex-row sm:flex-wrap sm:gap-x-8">
                            <Switch
                                className="items-center sm:w-auto"
                                label="Archived reports"
                                checked={archived}
                                onChange={setArchived}
                            />
                            <Switch
                                className="items-center sm:w-auto"
                                label="Filter by date"
                                checked={dated}
                                onChange={setDated}
                            />
                        </div>
                        {dated && (
                            <div className="grid gap-3 sm:grid-cols-2">
                                <DatePicker
                                    label="From"
                                    value={from}
                                    onChange={(date) => {
                                        setFrom(date);
                                        if (date > until) setUntil(date);
                                    }}
                                />
                                <DatePicker
                                    label="Until"
                                    value={until}
                                    minimumDate={from}
                                    onChange={setUntil}
                                />
                            </div>
                        )}
                    </FilterBar>
                    {inbox.isError && linked && (
                        <Notice tone="warning">
                            Could not check for requests in linked chats.
                        </Notice>
                    )}
                    {query.isPending && <LoadingState label="Loading reports…" />}
                    {rows.length > 0 && (
                        <EventTimeline
                            presentation="feed"
                            events={rows.map((report) => ({
                                id: report.id,
                                time: report.createdAt,
                                tone: "neutral",
                                title: (
                                    <Link
                                        id={`report-${report.id}`}
                                        to="/reports/$reportId"
                                        resetScroll={false}
                                        params={{ reportId: report.id }}
                                        className="inline-flex items-baseline gap-2 rounded text-base leading-snug font-semibold tracking-tight wrap-anywhere text-primary-50 hover:text-accent-300"
                                    >
                                        {report.title}
                                        <ArrowUpRight
                                            size={15}
                                            className="shrink-0 self-center text-accent-300"
                                            aria-hidden="true"
                                        />
                                    </Link>
                                ),
                                badge: report.outcome && (
                                    <Badge tone={miraStatusTone(report.outcome)}>
                                        {reportOutcomes[report.outcome]}
                                    </Badge>
                                ),
                                detail: (
                                    <>
                                        {report.conversationId &&
                                            pending.has(report.conversationId) && (
                                                <Link
                                                    to="/mira/$conversationId"
                                                    params={{
                                                        conversationId:
                                                            report.conversationId,
                                                    }}
                                                    className="inline-flex min-h-11 items-center gap-2 rounded text-sm font-medium text-amber-300 hover:underline focus-visible:outline-2 focus-visible:outline-accent-300"
                                                >
                                                    <MessageCircleQuestion
                                                        size={16}
                                                        aria-hidden="true"
                                                        className="shrink-0"
                                                    />
                                                    Review request in linked chat
                                                </Link>
                                            )}
                                        <div className="mt-1 line-clamp-3 max-w-prose text-sm leading-6 wrap-anywhere text-primary-300">
                                            {report.preview}
                                        </div>
                                        <div className="mt-2 flex flex-wrap items-center gap-2 text-xs text-primary-400">
                                            <span className="capitalize">
                                                {report.kind}
                                            </span>
                                            <span aria-hidden="true">·</span>
                                            <span className="capitalize">
                                                {report.source}
                                            </span>
                                        </div>
                                    </>
                                ),
                            }))}
                        />
                    )}
                    {!query.isPending && !query.isError && rows.length === 0 && (
                        <EmptyState
                            icon={FileText}
                            title={
                                search || activeFilters
                                    ? "No matching reports"
                                    : "No reports yet"
                            }
                            description={
                                search || activeFilters
                                    ? "Try another search or clear your filters."
                                    : "Published reports will appear here."
                            }
                            action={
                                (search || activeFilters > 0) && (
                                    <Button
                                        icon={FilterX}
                                        variant="secondary"
                                        size="sm"
                                        onClick={clearFilters}
                                    >
                                        Clear filters
                                    </Button>
                                )
                            }
                        />
                    )}
                    <InfiniteScrollTrigger
                        itemCount={query.data?.pages.length ?? 0}
                        hasMore={query.hasNextPage}
                        loading={query.isFetchingNextPage}
                        refreshing={query.isRefetching}
                        error={query.isError ? query.error : undefined}
                        onLoadMore={() =>
                            void (query.isRefetchError
                                ? query.refetch()
                                : query.fetchNextPage())
                        }
                    />
                </SectionPanel>
            </SectionContent>
            <Outlet />
        </>
    );
}
