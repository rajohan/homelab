import { Button, ErrorNotice, Inspector } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Cable, ListChecks } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import {
    allConnections,
    type ConnectionResult,
    type ConnectionTarget,
} from "./connectionChecks";
import { ConnectionRow } from "./ConnectionRow";
import { useExpired } from "./useExpired";
import { useOperation } from "./useOperation";

type Results = Partial<Record<ConnectionTarget, ConnectionResult>>;

/** Only poll an accepted, time-limited GitHub ticket. All other tests run on demand.
 * @param props - Return to Connections without changing any grants.
 * @returns Private results for this inspection, with single-target and batch controls.
 */
export function ConnectionPanel({ onClose }: { readonly onClose: () => void }) {
    const [results, setResults] = useState<Results>({});
    const [deadline, setDeadline] = useState(0);
    const lifetime = useRef<AbortController | null>(null);
    useEffect(() => () => lifetime.current?.abort(), []);
    const check = useOperation(
        async (targets: typeof allConnections, signal) => {
            const active = lifetime.current;
            if (!active) throw new Error("Open integration checks again.");
            const batch = await api.mira.checkConnections.mutate(
                { targets },
                { signal: AbortSignal.any([signal, active.signal]) }
            );
            active.signal.throwIfAborted();
            signal.throwIfAborted();
            if (batch.some((row) => row.requestId)) setDeadline(Date.now() + 80_000);
            setResults((prev) => {
                const next = { ...prev };
                for (const row of batch) next[row.target] = row;
                return next;
            });
            return batch;
        },
        undefined,
        () => lifetime.current?.signal
    );
    const requestId = results.github?.requestId;
    const timeout = useExpired(deadline);
    const follow = useQuery({
        queryKey: ["connection-check", requestId],
        queryFn: async ({ signal }) => {
            if (!requestId) throw new Error("Run the GitHub check again.");
            const [row] = await api.mira.checkConnections.mutate(
                { targets: ["github"], requestId },
                { signal }
            );
            if (!row || row.target !== "github")
                throw new Error("GitHub did not return a check result.");
            return row;
        },
        enabled: !!requestId && !timeout,
        refetchInterval: (q) =>
            q.state.data?.state === "pending" && !q.state.error ? 1800 : false,
        gcTime: 0,
        staleTime: Infinity,
        retry: false,
        refetchOnReconnect: false,
        refetchOnWindowFocus: false,
    });
    const rows = { ...results };
    if (requestId) {
        if (follow.data) rows.github = follow.data;
        if (follow.error || (timeout && rows.github?.state === "pending")) {
            rows.github = {
                target: "github",
                state: "failed",
                requestId: null,
                checkedAt: null,
                detail: "The GitHub check could not be confirmed. Try again.",
            };
        }
    }
    const pending = check.isPending ? check.variables : undefined;
    const waiting = rows.github?.state === "pending";
    const checkingAll = pending?.length === allConnections.length;
    const count = Object.keys(rows).length;
    const passed = Object.values(rows).filter((r) => r?.state === "passed").length;
    const earliest = Math.min(
        ...Object.values(rows).flatMap((item) =>
            item?.checkedAt ? [Date.parse(item.checkedAt)] : []
        )
    );
    const old = useExpired(Number.isFinite(earliest) ? earliest + 300_000 : 0);
    let status = "Read-only checks";
    if (pending) status = "Checking…";
    else if (waiting) status = "Waiting for GitHub…";
    else if (count > 0) status = old ? "Earlier results" : `${passed} of ${count} passed`;
    function start(targets: typeof allConnections) {
        if (pending || (waiting && targets.includes("github"))) return;
        lifetime.current?.abort();
        lifetime.current = new AbortController();
        setResults(
            Object.fromEntries(
                Object.entries(rows).filter(([k]) => !targets.some((t) => t === k))
            )
        );
        check.mutate(targets);
    }
    return (
        <Inspector
            icon={Cable}
            title="Integration checks"
            returnTo="connections"
            onClose={onClose}
        >
            <div className="space-y-3">
                <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
                    <output className="text-sm text-primary-300 tabular-nums">
                        {status}
                    </output>
                    <Button
                        icon={ListChecks}
                        size="sm"
                        disabled={!checkingAll && (!!pending || waiting)}
                        busy={checkingAll}
                        onClick={() => start(allConnections)}
                    >
                        Check all
                    </Button>
                </div>
                {check.error && check.variables?.length !== 1 && (
                    <ErrorNotice error={check.error} />
                )}
                <ul
                    aria-label="Integration checks"
                    className="divide-y divide-primary-700"
                >
                    {allConnections.map((target) => (
                        <ConnectionRow
                            key={target}
                            target={target}
                            result={rows[target]}
                            error={
                                check.variables?.length === 1 &&
                                check.variables[0] === target
                                    ? check.error
                                    : null
                            }
                            disabled={!!pending || (target === "github" && waiting)}
                            busy={
                                (!checkingAll && !!pending?.includes(target)) ||
                                (target === "github" && waiting)
                            }
                            onCheck={() => start([target])}
                        />
                    ))}
                </ul>
            </div>
        </Inspector>
    );
}
