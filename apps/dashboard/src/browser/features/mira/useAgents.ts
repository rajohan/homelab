import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Share the operator's specialist agents between the library and chat settings.
 * @param enabled - Defer loading until a specialist is needed.
 * @returns The agents by name.
 */
export function useAgents(enabled = true) {
    return useQuery({
        enabled,
        queryKey: ["operations", "mira", "agents"],
        queryFn: ({ signal }) => api.mira.agents.list.query(undefined, { signal }),
    });
}
