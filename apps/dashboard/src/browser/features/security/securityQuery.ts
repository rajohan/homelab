import { queryRefresh } from "@homelab/ui";
import { queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";

/** The mode, the lists and every confirmation read one cached status with one freshness boundary. */
export const securityOverview = queryOptions({
    queryKey: ["operations", "security"],
    queryFn: ({ signal }) => api.security.overview.query(undefined, { signal }),
    ...queryRefresh("normal"),
    retry: false,
});

/** UniFi uses its own log permission. Missing logs never disable the Edge controls. */
export const routerReport = queryOptions({
    queryKey: ["operations", "unifi-threats"],
    queryFn: ({ signal }) => api.security.router.query(undefined, { signal }),
    ...queryRefresh("normal"),
    retry: false,
});
