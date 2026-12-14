import { queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Share the shell's worker feed. Other panels can observe it without polling again. */
export const jobActivityQuery = queryOptions({
    queryKey: ["operations", "jobs", "activity"],
    queryFn: ({ signal }) => api.jobs.activity.query(undefined, { signal }),
    retry: false,
});
