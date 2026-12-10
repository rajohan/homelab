import { queryRefresh } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

const shown = queryRefresh("fast");
const hidden = queryRefresh("slow");

/**
 * The operator's unread messages in active conversations, in all and by channel, agent
 * and Mira, shared by the navigation, the tab title and the chat sidebar. It is read
 * again with the conversation list and, less often, while the tab is hidden, so the tab
 * title still tells of new replies.
 * @returns The query for the totals.
 */
export function useUnreadTotals() {
    return useQuery({
        queryKey: ["operations", "mira", "conversations", "unread"],
        queryFn: ({ signal }) =>
            api.mira.conversations.unread.query(undefined, { signal }),
        ...shown,
        refetchInterval: () =>
            document.hidden ? hidden.refetchInterval : shown.refetchInterval,
        refetchIntervalInBackground: true,
        retry: false,
    });
}
