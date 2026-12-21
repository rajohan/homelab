import {
    ActivityPanel,
    EmptyState,
    LoadingState,
    Notice,
    Popover,
    type PopoverControl,
    queryRefresh,
    readFailed,
    RetryNotice,
    ScrollList,
    SummaryStrip,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Cog } from "lucide-react";
import { type Ref, useState } from "react";

import { DetailPanel } from "../../layout/DetailPanel";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { RestartActivityDialog } from "../maintenance/RestartActivityDialog";
import { UnreadBadge } from "../mira/UnreadBadge";
import { JobActivityItem } from "./JobActivityItem";
import { jobActivityQuery } from "./jobActivityQuery";
import { useJobCompletionRefresh } from "./useJobCompletionRefresh";

const dismissalKey = "homelab:job-activity:dismissed";
type ActivitySelection = {
    kind: "job" | "batch" | "controller";
    id: string;
    label: string;
};

function readDismissed(): ReadonlySet<string> {
    try {
        const stored: unknown = JSON.parse(
            globalThis.localStorage.getItem(dismissalKey) ?? "[]"
        );
        return new Set(
            Array.isArray(stored)
                ? stored
                      .slice(-1000)
                      .filter(
                          (id): id is string =>
                              typeof id === "string" &&
                              /^(?:(?:batch|controller):)?[a-f\d-]{36}$/i.test(id)
                      )
                : []
        );
    } catch {
        return new Set();
    }
}

/**
 * Keep the current operator's jobs accessible across routes and browser refreshes.
 * @returns An animated header trigger and an on-demand activity panel with optional details.
 */
export function JobActivity({
    controlRef,
}: {
    readonly controlRef?: Ref<PopoverControl>;
}) {
    const [selected, setSelected] = useInspectorSelection<ActivitySelection>();
    const [dismissed, setDismissed] = useState(readDismissed);
    function dismiss(id: string) {
        const merged = new Set([...dismissed, ...readDismissed(), id]);
        const next = new Set([...merged].slice(-1000));
        setDismissed(next);
        try {
            // Store only opaque completed-run IDs, never messages or job payloads.
            globalThis.localStorage.setItem(dismissalKey, JSON.stringify([...next]));
        } catch {
            // Restricted storage must not prevent dismissal in the current page.
        }
    }
    const query = useQuery({
        ...jobActivityQuery,
        ...queryRefresh("fast"),
        refetchInterval: (current) =>
            queryRefresh(
                current.state.data?.runs.some((run) => !run.finishedAt) ||
                    current.state.data?.restarts?.some((run) => !run.finishedAt)
                    ? "progress"
                    : "fast"
            ).refetchInterval,
    });
    useJobCompletionRefresh(query.data?.runs);
    const runs = [
        ...(query.data?.runs ?? []).map((run) => ({
            ...run,
            kind: "job" as const,
            key: run.id,
        })),
        ...(query.data?.restarts ?? []).map((run) => ({
            ...run,
            key: `${run.kind}:${run.id}`,
        })),
    ]
        .filter(
            (run) =>
                run.state === "queued" ||
                run.state === "running" ||
                !dismissed.has(run.key)
        )
        .toSorted(
            (left, right) =>
                Number(Boolean(left.finishedAt)) - Number(Boolean(right.finishedAt)) ||
                Date.parse(right.finishedAt ?? right.createdAt) -
                    Date.parse(left.finishedAt ?? left.createdAt) ||
                right.key.localeCompare(left.key)
        );
    const running = runs.filter((run) => run.state === "running").length;
    const queued = runs.filter((run) => run.state === "queued").length;
    const active = running + queued;
    const failed = readFailed(query);
    const summary = query.isPending ? "Checking queue…" : undefined;
    const label = query.isPending
        ? "Worker activity, loading"
        : `Worker activity, ${running} running, ${queued} queued`;
    return (
        <>
            <Popover
                controlRef={controlRef}
                layout="feed"
                panelClassName="shell-feed"
                label={failed ? "Worker activity, status unavailable" : label}
                trigger={
                    <span className="relative flex">
                        <Cog
                            size={20}
                            aria-hidden="true"
                            className={
                                running > 0 && !query.isError
                                    ? "text-accent-400 motion-safe:animate-[spin_3s_linear_infinite]"
                                    : undefined
                            }
                        />
                        {!query.isError && (
                            <UnreadBadge
                                count={active}
                                corner={{ ring: "ring-primary-950" }}
                            />
                        )}
                        {failed && (
                            <span
                                aria-hidden="true"
                                className="absolute -top-1 -right-1 size-2 rounded-full bg-amber-400"
                            />
                        )}
                    </span>
                }
            >
                {({ close }) => (
                    <ActivityPanel
                        title="Worker activity"
                        icon={Cog}
                        onClose={close}
                        summary={failed ? "Status unavailable" : summary}
                        feed={{
                            controls: query.data && !query.isError && (
                                <SummaryStrip
                                    label="Your job counts"
                                    items={[
                                        {
                                            label: "Running",
                                            value: running,
                                            tone: "info",
                                        },
                                        { label: "Queued", value: queued },
                                    ]}
                                />
                            ),
                        }}
                    >
                        {(query.isPending || failed || runs.length === 0) && (
                            <div className="space-y-3 p-3 sm:p-4">
                                {query.isPending && !failed && (
                                    <LoadingState label="Loading job activity…" />
                                )}
                                {failed && (
                                    <RetryNotice query={query}>
                                        <Notice tone={query.data ? "warning" : "danger"}>
                                            {query.data
                                                ? "Job activity may be out of date."
                                                : "Could not load job activity."}
                                        </Notice>
                                    </RetryNotice>
                                )}
                                {!query.isPending &&
                                    !query.isError &&
                                    runs.length === 0 && (
                                        <EmptyState
                                            compact
                                            icon={Cog}
                                            title="No active jobs"
                                        />
                                    )}
                            </div>
                        )}
                        {runs.length > 0 && (
                            <ScrollList
                                label="Your job activity"
                                rows={runs}
                                getKey={(run) => run.key}
                                className="rounded-none"
                                itemClassName="border-t border-primary-700 pb-0 data-[index=0]:border-t-0"
                                renderItem={(run) => (
                                    <JobActivityItem
                                        run={run}
                                        unavailable={query.isError}
                                        onSelect={() => {
                                            close();
                                            setSelected({
                                                kind: run.kind,
                                                id: run.id,
                                                label: run.label,
                                            });
                                        }}
                                        onDismiss={() => dismiss(run.key)}
                                    />
                                )}
                            />
                        )}
                    </ActivityPanel>
                )}
            </Popover>
            {selected?.kind === "job" && (
                <DetailPanel
                    key={selected.id}
                    initial={{ kind: "job", id: selected.id }}
                    onClose={() => setSelected(undefined)}
                />
            )}
            {selected && selected.kind !== "job" && (
                <RestartActivityDialog
                    key={selected.id}
                    kind={selected.kind}
                    id={selected.id}
                    title={selected.label}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </>
    );
}
