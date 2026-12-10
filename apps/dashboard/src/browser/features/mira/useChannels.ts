import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Share the operator's channels between the sidebar, the welcome screen and the chat.
 * @returns The channels by name, with their members and leader.
 */
export function useChannels() {
    return useQuery({
        queryKey: ["operations", "mira", "conversations", "channels"],
        queryFn: ({ signal }) => api.mira.channels.list.query(undefined, { signal }),
    });
}
