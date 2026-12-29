import type { MiraChatSettings } from "@homelab/contracts/mira";
import type {
    MiraBrowserAccessSummary,
    MiraBrowserConsole,
} from "@homelab/contracts/miraBrowser";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

const browserKey = (id: string) => ["operations", "mira", "browser-access", id];

/** Read the active grant. Only a live browser needs status updates.
 * @param conversationId - Chat whose tabs the operator can open.
 * @returns The active browser grant and its loading state.
 */
export function useBrowserAccess(conversationId: string) {
    return useQuery({
        queryKey: browserKey(conversationId),
        queryFn: ({ signal }) =>
            api.mira.browser.list.query({ conversationId }, { signal }),
        refetchInterval: (query) => {
            const grant = query.state.data?.[0];
            if (!grant || grant.state === "closed") return false;
            return grant.state === "pending" ? 750 : 5000;
        },
        retry: false,
    });
}

/** Open the same workspace from a draft or a saved chat.
 * @param id - Stable chat ID, including a draft before its first message.
 * @param opened - Present the live grant when the host accepts the request.
 * @param draft - The same initial settings and optional channel as the first message.
 * @returns The launch action and its status.
 */
export function useOpenChatBrowser(
    id: string,
    opened: (grant: MiraBrowserAccessSummary) => void,
    draft?: { readonly initialSettings: MiraChatSettings; readonly channelId?: string }
) {
    const queries = useQueryClient();
    type Launch = string | MiraBrowserConsole["switchToPc"] | undefined;
    return useOperation(async (source: Launch, signal) => {
        const grant = await api.mira.browser.open.mutate(
            {
                conversationId: id,
                ...(source && typeof source === "object"
                    ? { switchToPc: source }
                    : { ...draft, ...(source && { resumeFrom: source }) }),
            },
            { signal }
        );
        const key = browserKey(id);
        // A list request started before opening can still contain the previous grant.
        await queries.cancelQueries({ queryKey: key, exact: true });
        queries.setQueryData(key, [grant]);
        opened(grant);
    });
}
