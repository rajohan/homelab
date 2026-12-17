import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Share saved flows across Settings, specialist profiles and chat.
 * @returns The current operator's editable definitions.
 */
export function useFlows() {
    return useQuery({
        queryKey: ["operations", "mira", "flows"],
        queryFn: ({ signal }) => api.mira.flows.list.query(undefined, { signal }),
    });
}
