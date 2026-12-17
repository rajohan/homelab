import { queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";

export const logSources = queryOptions({
    queryKey: ["operations", "logs", "sources"],
    queryFn: ({ signal }) => api.logs.sources.query({}, { signal }),
    staleTime: 300_000,
    retry: false,
});
