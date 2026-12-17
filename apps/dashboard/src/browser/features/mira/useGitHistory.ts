import type { GitHistory, GitTarget } from "@homelab/contracts/mira";
import { useInfiniteQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Share the paged, locally recorded activity between a chat shortcut and its pane.
 * @param target - The current conversation or task.
 * @param active - Whether work is ongoing and needs a faster refresh.
 * @returns The linked pull requests, local edits and verified job metadata.
 */
export function useGitHistory(target: GitTarget, active: boolean) {
    return useInfiniteQuery({
        queryKey: ["operations", "mira", "git", target.kind, target.id],
        gcTime: 0,
        initialPageParam: null as GitHistory["nextCursor"],
        queryFn: ({ pageParam, signal }) =>
            api.mira.git.history.query({ target, before: pageParam }, { signal }),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: (state) => {
            const pending = state.state.data?.pages.some((page) =>
                page.rows.some((row) =>
                    ["running", "queued", "publishing"].includes(row.state)
                )
            );
            return active || pending ? 4000 : 30_000;
        },
    });
}
