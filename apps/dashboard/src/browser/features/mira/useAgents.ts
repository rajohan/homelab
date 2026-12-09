import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Share the operator's specialist agents between the library and chat settings.
 * @returns The agents by name.
 */
export function useAgents() {
    return useQuery({
        queryKey: ["operations", "mira", "agents"],
        queryFn: ({ signal }) => api.mira.agents.list.query(undefined, { signal }),
    });
}
