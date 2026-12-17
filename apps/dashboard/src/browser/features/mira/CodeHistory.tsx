import {
    EmptyState,
    FeedRow,
    listContinuation,
    QueryStatus,
    ScrollList,
    Timestamp,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { GitPullRequest, Terminal } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { type ActionRequest, ActionReview } from "./ActionReview";
import { ActionStatus } from "./ActionStatus";
import { codeJobPhase } from "./codeJobPresentation";

type Page = Awaited<ReturnType<typeof api.mira.code.history.query>>;

/** Show each proposal alongside its original check and standalone Main runs in the same list.
 * @returns A windowed history. Full command output and change details load only on selection.
 */
export function CodeHistory() {
    const [selected, setSelected] = useState<Pick<ActionRequest, "id" | "kind">>();
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "code", "history"],
        initialPageParam: undefined as NonNullable<Page["nextCursor"]> | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.mira.code.history.query(pageParam ? { before: pageParam } : {}, {
                signal,
            }),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: 5000,
    });
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    return (
        <>
            {rows.length === 0 ? (
                query.isSuccess ? (
                    <EmptyState message="No code runs or pull requests yet." />
                ) : (
                    <QueryStatus query={query} label="Loading code history…" />
                )
            ) : (
                <ScrollList
                    label="Code runs and pull requests"
                    triggerPrefix="code-record"
                    rows={rows}
                    getKey={(row) => `${row.kind}:${row.id}`}
                    framed
                    renderItem={(row) => {
                        const job = row.kind === "job";
                        const stopping =
                            job && row.cancelRequested && row.cleanup === "pending";
                        const Icon = job ? Terminal : GitPullRequest;
                        const detail = job
                            ? "Main"
                            : `${row.number ? `PR #${row.number}` : "Pull request"} · ${row.commit.slice(0, 12)}`;
                        const progress =
                            job && row.state === "running"
                                ? codeJobPhase(row)
                                : row.message;
                        return (
                            <FeedRow
                                render={(props) => (
                                    <button
                                        {...props}
                                        type="button"
                                        id={`code-record-${row.kind}:${row.id}`}
                                        onClick={() =>
                                            setSelected({ kind: row.kind, id: row.id })
                                        }
                                    />
                                )}
                                icon={<Icon className="text-accent-300" />}
                                status={
                                    <ActionStatus
                                        state={stopping ? "stopping" : row.state}
                                        cleaning={job && row.cleanup === "pending"}
                                    />
                                }
                                detail={
                                    <span className="mt-0.5 grid gap-0.5 text-xs leading-5 text-primary-400">
                                        <span className="flex flex-wrap items-baseline gap-x-3">
                                            <span>{detail}</span>
                                            <Timestamp value={row.updatedAt} />
                                        </span>
                                        {progress && (
                                            <span className="line-clamp-2 text-primary-300">
                                                {progress}
                                            </span>
                                        )}
                                    </span>
                                }
                            >
                                <span className="font-medium">{row.title}</span>
                            </FeedRow>
                        );
                    }}
                    continuation={listContinuation(query, "Loading older code activity…")}
                />
            )}
            {selected && (
                <ActionReview
                    key={selected.kind + selected.id}
                    action={selected}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </>
    );
}
