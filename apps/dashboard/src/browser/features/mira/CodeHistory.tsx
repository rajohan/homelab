import { EmptyState, listContinuation, QueryStatus, ScrollList } from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { GitPullRequest, Terminal } from "lucide-react";

import { api } from "../../api/client";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { InventoryRow } from "../operations/InventoryRow";
import { type ActionRequest, ActionReview } from "./ActionReview";
import { ActionStatus } from "./ActionStatus";
import { codeJobPhase } from "./codeJobPresentation";

type Page = Awaited<ReturnType<typeof api.mira.code.history.query>>;

/** Show each proposal alongside its original check and standalone Main runs in the same list.
 * @returns A windowed history. Full command output and change details load only on selection.
 */
export function CodeHistory() {
    const [selected, setSelected] =
        useInspectorSelection<Pick<ActionRequest, "id" | "kind">>();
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
                <div className="p-4 sm:p-5">
                    <QueryStatus query={query} label="Loading code history…" />
                    {query.isSuccess && (
                        <EmptyState message="No code runs or pull requests yet." />
                    )}
                </div>
            ) : (
                <ScrollList
                    label="Code runs and pull requests"
                    triggerPrefix="code-record"
                    rows={rows}
                    getKey={(row) => `${row.kind}:${row.id}`}
                    framed
                    className="rounded-none border-0 bg-transparent"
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
                            <InventoryRow
                                id={"code-record-" + row.kind + ":" + row.id}
                                title={row.title}
                                selected={
                                    selected?.id === row.id && selected.kind === row.kind
                                }
                                onSelect={() =>
                                    setSelected({ kind: row.kind, id: row.id })
                                }
                                icon={<Icon size={18} />}
                                status={
                                    <ActionStatus
                                        state={stopping ? "stopping" : row.state}
                                        cleaning={job && row.cleanup === "pending"}
                                    />
                                }
                                time={row.updatedAt}
                                timeLabel="Updated"
                                description={progress}
                            >
                                <span>{detail}</span>
                            </InventoryRow>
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
