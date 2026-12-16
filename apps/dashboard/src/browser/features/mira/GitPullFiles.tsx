import type { GitPull, GitTarget } from "@homelab/contracts/mira";
import { Badge, Button, ErrorNotice, Notice, Timestamp } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, ArrowRight, GitMerge, RefreshCw } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { ChatDiffPreview } from "./ChatDiffPreview";
import { DiffTotals } from "./DiffTotals";

function stateLabel(pull: GitPull) {
    if (pull.merged) return "Merged";
    if (pull.state === "closed") return "Closed";
    return pull.draft ? "Draft" : "Open";
}

/** Request one pinned GitHub page at a time and refuse to combine two PR revisions.
 * @param props - Explicitly linked Homelab PR, scope and the commit published by Mira if known.
 * @returns An operator-triggered inspection with navigation, evidence and a fallback for omitted patches.
 */
export function GitPullFiles({
    target,
    number,
    recorded,
    local,
    actions,
}: {
    readonly target: GitTarget;
    readonly number: number;
    readonly recorded: string | null;
    readonly local: ReactNode;
    readonly actions: (inspect: ReactNode) => ReactNode;
}) {
    const [live, setLive] = useState(false);
    const inspect = useRef<HTMLButtonElement>(null);
    const [before, setBefore] = useState<GitPull>();
    const request = useOperation((page: number, signal) =>
        api.mira.git.inspect.mutate({ target, number, page }, { signal })
    );
    const ticket = request.data?.id;
    const response = useQuery({
        queryKey: ["operations", "mira", "git-page", target.kind, target.id, ticket],
        queryFn: ({ signal }) =>
            api.mira.git.result.query({ target, id: ticket ?? "" }, { signal }),
        enabled: live && !!ticket,
        gcTime: 0,
        retry: false,
        refetchInterval: (current) =>
            current.state.data?.pending && !current.state.error ? 1500 : false,
    });
    const busy =
        request.isPending ||
        (!!ticket &&
            !response.error &&
            (response.isPending || response.data?.pending === true));
    const error = request.error ?? response.error;
    const data = !error && live && response.data?.data;
    const drifted = !!(
        data &&
        before &&
        (data.head !== before.head || data.base !== before.base)
    );
    const inspectLabel = live && ticket ? "Refresh GitHub" : "Inspect GitHub";
    function read(page: number, previous?: GitPull) {
        if (busy) return;
        if (previous) {
            inspect.current?.focus({ preventScroll: true });
            inspect.current?.scrollIntoView({ block: "nearest" });
        }
        setLive(true);
        setBefore(previous);
        request.mutate(page);
    }
    return (
        <>
            {actions(
                <Button
                    ref={inspect}
                    title={inspectLabel}
                    aria-label={busy ? "Inspecting GitHub…" : inspectLabel}
                    icon={RefreshCw}
                    variant="secondary"
                    size="sm"
                    busy={busy}
                    busyLabel="Inspecting GitHub…"
                    onClick={() => read(1)}
                >
                    <span className="@max-[13rem]/diff:sr-only">
                        <span className="@max-[25rem]/diff:hidden">{inspectLabel}</span>
                        <span className="@min-[25rem]/diff:hidden">GitHub</span>
                    </span>
                </Button>
            )}
            {live && (
                <section aria-label="GitHub files" className="min-w-0 space-y-2">
                    <div className="flex min-w-0 items-center gap-2 empty:hidden">
                        {!!local && (
                            <Button
                                variant="secondary"
                                icon={ArrowLeft}
                                size="sm"
                                title="Recorded diff"
                                className="shrink-0 @max-[16rem]/diff:not-only:w-11 @max-[16rem]/diff:not-only:[&>span]:sr-only"
                                disabled={busy}
                                onClick={() => {
                                    setLive(false);
                                    request.reset();
                                    inspect.current?.focus({ preventScroll: true });
                                }}
                            >
                                <span>Recorded diff</span>
                            </Button>
                        )}
                        {data && !drifted && response.data?.observedAt && (
                            <span className="min-w-0 text-xs text-primary-400 not-only:ms-auto not-only:text-right">
                                Checked{" "}
                                <Timestamp
                                    className="justify-end"
                                    value={response.data.observedAt}
                                />
                            </span>
                        )}
                    </div>
                    {error && <ErrorNotice error={error} />}
                    {drifted && (
                        <Notice tone="warning" urgent={false}>
                            The base or head changed. Refresh GitHub to start at the new
                            revision.
                        </Notice>
                    )}
                    {data && !drifted && (
                        <>
                            <div className="space-y-2 rounded-xl border border-white/8 bg-white/4 p-3">
                                <div className="flex min-w-0 flex-wrap items-start gap-2">
                                    <Badge
                                        tone={
                                            data.state === "open" ? "positive" : "neutral"
                                        }
                                    >
                                        {stateLabel(data)}
                                    </Badge>
                                    <h4 className="min-w-0 flex-1 basis-40 text-sm font-medium wrap-anywhere text-primary-50">
                                        {data.title}
                                    </h4>
                                </div>
                                <div className="flex min-w-0 items-start gap-1.5 text-xs wrap-anywhere text-primary-300">
                                    <GitMerge
                                        className="shrink-0"
                                        size={15}
                                        aria-hidden="true"
                                    />
                                    <span>
                                        {data.headBranch}{" "}
                                        <code title={data.head}>
                                            {data.head.slice(0, 8)}
                                        </code>{" "}
                                        → {data.baseBranch}
                                    </span>
                                </div>
                                <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-primary-300">
                                    <span>
                                        {data.totalFiles}{" "}
                                        {data.totalFiles === 1 ? "file" : "files"}
                                    </span>
                                    <DiffTotals
                                        added={data.additions}
                                        removed={data.deletions}
                                    />
                                </div>
                            </div>
                            {recorded && recorded !== data.head && (
                                <Notice tone="warning" urgent={false}>
                                    GitHub has a different commit. The recorded check
                                    covers the earlier revision.
                                </Notice>
                            )}
                            {data.files.length > 0 && (
                                <ChatDiffPreview
                                    key={data.head + data.page}
                                    changes={data.files}
                                />
                            )}
                            {data.truncated && (
                                <Notice tone="warning" urgent={false}>
                                    Some files are unavailable here. Open the pull request
                                    for the full list.
                                </Notice>
                            )}
                            {(data.nextPage || data.page > 1) && (
                                <div className="flex flex-wrap items-center justify-between gap-1">
                                    <Button
                                        variant="secondary"
                                        icon={ArrowLeft}
                                        size="sm"
                                        disabled={busy || data.page <= 1}
                                        onClick={() => read(data.page - 1, data)}
                                    >
                                        Previous
                                    </Button>
                                    <span className="text-xs text-primary-400">
                                        Page {data.page}
                                    </span>
                                    <Button
                                        variant="secondary"
                                        icon={ArrowRight}
                                        size="sm"
                                        disabled={busy || !data.nextPage}
                                        onClick={() => read(data.page + 1, data)}
                                    >
                                        Next
                                    </Button>
                                </div>
                            )}
                        </>
                    )}
                </section>
            )}
            {!live && local}
        </>
    );
}
