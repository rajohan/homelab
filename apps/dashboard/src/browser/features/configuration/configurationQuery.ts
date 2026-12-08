import { queryRefresh } from "@homelab/ui";
import { queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Each host's last configuration report, as the worker stored it. */
export const configurationQuery = queryOptions({
    queryKey: ["operations", "updates", "configuration"],
    queryFn: ({ signal }) => api.updates.configuration.query(undefined, { signal }),
    ...queryRefresh("normal"),
    retry: false,
});

/** One host's stored configuration report. */
export type HostConfiguration = Awaited<
    ReturnType<typeof api.updates.configuration.query>
>[number];
