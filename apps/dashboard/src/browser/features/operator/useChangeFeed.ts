import type { Session } from "@homelab/contracts/generated/http";
import { queryRefresh } from "@homelab/ui";
import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";

import { api } from "../../api/client";

type Page = Awaited<ReturnType<typeof api.workspace.changes.query>>;
export type Change = Page["changes"][number];
export type ChangeCategory = Parameters<typeof api.workspace.changes.query>[0]["filter"];

const day = 86_400_000;

function previous(key: string | undefined) {
    try {
        const time = key ? Date.parse(localStorage.getItem(key) ?? "") : Number.NaN;
        if (Number.isFinite(time) && time > Date.now() - 31 * day && time < Date.now())
            return new Date(time).toISOString();
    } catch {
        // Storage access is optional in private browsing.
    }
    return;
}

/** Keep the previous foreground observation stable while the operator inspects other pages.
 * @returns A device-local boundary per signed-in user, or a labelled first-day window. */
export function useVisit() {
    const client = useQueryClient();
    const user = client.getQueryData<Session>(["identity", "session"])?.userId;
    const key = user ? "homelab:overview:last-seen:" + user : undefined;
    const [visit, setVisit] = useState(
        () =>
            (
                client.getQueryData<{ start: string | undefined }>([
                    "overview-visit",
                    user,
                ]) ?? { start: previous(key) }
            ).start
    );
    useEffect(() => {
        client.setQueryData(["overview-visit", user], { start: visit });
        const visible = () => {
            if (document.visibilityState !== "visible") return;
            const last = previous(key);
            if (last && Date.now() - Date.parse(last) > 5 * 60_000) setVisit(last);
        };
        document.addEventListener("visibilitychange", visible);
        return () => document.removeEventListener("visibilitychange", visible);
    }, [client, key, user, visit]);
    const [yesterday] = useState(() => lookback(1));
    return { since: visit ?? yesterday, known: visit !== undefined, key };
}

/** Keep the cursor attached to its original filters and avoid re-polling deep history.
 * @param since - Inclusive boundary, capped by the service at 31 days.
 * @param filter - Category, automatic activity, or problems only.
 * @param search - Short title and actor filter kept out of the URL.
 * @param overview - Use a short, regularly refreshed first page on Overview.
 * @returns Server pages in reverse chronological order. */
export function useChangeFeed(
    since: string,
    filter: ChangeCategory,
    search: string,
    overview = false
) {
    const query = useInfiniteQuery({
        queryKey: ["operations", "workspace", "changes", since, filter, search, overview],
        initialPageParam: null as Page["next"],
        queryFn: ({ signal, pageParam }) =>
            api.workspace.changes.query(
                {
                    since,
                    filter,
                    limit: overview ? 8 : 40,
                    ...(pageParam ? { before: pageParam } : {}),
                    ...(search ? { search } : {}),
                },
                { signal }
            ),
        getNextPageParam: (last) => last.next ?? undefined,
        ...(overview ? queryRefresh("normal") : { refetchOnWindowFocus: false }),
        gcTime: search ? 0 : 60_000,
        retry: false,
    });
    return { query, rows: query.data?.pages.flatMap((page) => page.changes) ?? [] };
}

/** Compute a fixed lower bound on demand, including when reopening the inspector.
 * @param days - Length of the past period.
 * @returns ISO timestamp that stays fixed for paging. */
export function lookback(days: number) {
    return new Date(Date.now() - days * day).toISOString();
}
