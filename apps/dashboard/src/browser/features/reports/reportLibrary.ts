import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { reportPreviews } from "@homelab/markdown/preview";
import { type InfiniteData, infiniteQueryOptions } from "@tanstack/react-query";
import {
    ClipboardList,
    FileChartColumn,
    FileText,
    Lightbulb,
    Newspaper,
} from "lucide-react";

import { api } from "../../api/client";

type Input = ToolContracts["mira_reports_list"]["input"];
type Kind = NonNullable<Input["kind"]>;
export type Report = ToolContracts["mira_reports_list"]["output"]["rows"][number];
export type ReportPreview = Omit<Report, "markdown"> & { preview: string };
export type ReportFilters = {
    view: "library" | "issues" | "archive";
    search: string;
    kind: Kind | "all";
    source: Report["source"] | "all";
    outcome: NonNullable<Report["outcome"]> | "all";
    range?: { from: Date; until: Date } | undefined;
};
export const defaultFilters: ReportFilters = {
    view: "library",
    search: "",
    kind: "all",
    source: "all",
    outcome: "all",
};
export const reportKinds = {
    brief: { label: "Brief", icon: Newspaper },
    summary: { label: "Summary", icon: FileChartColumn },
    improvement: { label: "Improvement", icon: Lightbulb },
    task: { label: "Task", icon: ClipboardList },
    other: { label: "Other", icon: FileText },
} satisfies Record<Kind, { label: string; icon: typeof FileText }>;
export const reportSources = {
    manual: "Manual",
    chat: "Conversation",
    automation: "Automation",
} satisfies Record<Report["source"], string>;

/** Return the document icon and a consistent label even for an unrecognized retained kind.
 * @param kind - The kind saved alongside the immutable snapshot.
 * @returns The matching document presentation or the generic report style.
 */
export function reportKind(kind: string) {
    return Object.hasOwn(reportKinds, kind)
        ? reportKinds[kind as Kind]
        : reportKinds.other;
}

function midnight(date: Date, offset = 0) {
    return new Date(
        date.getFullYear(),
        date.getMonth(),
        date.getDate() + offset
    ).toISOString();
}

/** Keep filters on the server side of the cursor and reuse excerpts only for identical revisions.
 * @param filters - The selected collection, dates in the operator's timezone and text criteria.
 * @returns Paginated history with an exclusive next-day upper bound, including on DST changes.
 */
export function reportLibrary({
    view,
    search,
    kind,
    source,
    outcome,
    range,
}: ReportFilters) {
    const filter = {
        search: search.trim(),
        archived: view === "archive",
        issues: view === "issues",
        ...(kind === "all" ? {} : { kind }),
        ...(source === "all" ? {} : { source }),
        ...(outcome === "all" ? {} : { outcome }),
        ...(range ? { from: midnight(range.from), until: midnight(range.until, 1) } : {}),
    } satisfies Input;
    return infiniteQueryOptions({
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
}
