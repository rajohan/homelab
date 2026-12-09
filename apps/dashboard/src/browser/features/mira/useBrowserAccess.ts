import { type MiraChatSettings, miraDefaultChatSettings } from "@homelab/contracts/mira";
import type { MiraBrowserAccessSummary } from "@homelab/contracts/miraBrowser";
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

/** The settings a new chat starts with: with the agent it was started with, outside a
 * channel. A channel's thread is given its leader by the server.
 * @param settings - The draft's settings.
 * @param start - The channel or agent the chat starts with.
 * @returns The settings to create the chat with.
 */
export function chatStart(
    settings: MiraChatSettings,
    start: { readonly channel?: string | undefined; readonly agent?: string | undefined }
): MiraChatSettings {
    return start.agent && !start.channel ? { ...settings, agent: start.agent } : settings;
}

/** Open the same workspace from a draft or a saved chat.
 * @param id - Stable chat ID, including a draft before its first message.
 * @param opened - Present the live grant when the host accepts the request.
 * @param draft - Create the chat with its draft model settings when necessary.
 * @param start - The channel or agent a chat created here starts with.
 * @returns The launch action and its status.
 */
export function useOpenChatBrowser(
    id: string,
    opened: (grant: MiraBrowserAccessSummary) => void,
    draft = false,
    start: {
        readonly channel?: string | undefined;
        readonly agent?: string | undefined;
    } = {}
) {
    const queries = useQueryClient();
    return useOperation(async (resumeFrom: string | undefined, signal) => {
        const settings = queries.getQueryData<{ settings?: MiraChatSettings }>([
            "mira-draft",
            id,
        ])?.settings;
        const grant = await api.mira.browser.open.mutate(
            {
                conversationId: id,
                ...(resumeFrom && { resumeFrom }),
                ...(draft && {
                    initialSettings: chatStart(
                        settings ?? miraDefaultChatSettings,
                        start
                    ),
                    ...(start.channel && { channelId: start.channel }),
                }),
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
