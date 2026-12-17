import type { UseQueryResult } from "@tanstack/react-query";

import { readFailed } from "../../lib/queryRefresh";
import { RetryNotice } from "../Alert/RetryNotice";
import { LoadingState } from "./LoadingState";

/**
 * Report a read in place while leaving any existing data and independent actions mounted.
 * @param props - The query with a loading label and an optional name for failures alongside other reads.
 * @returns Initial progress, a retry for a failed read, or nothing after success.
 */
export function QueryStatus({
    query,
    label,
    source,
}: {
    readonly query: Pick<
        UseQueryResult,
        "isPending" | "isError" | "errorUpdatedAt" | "error" | "isFetching" | "refetch"
    >;
    readonly label: string;
    readonly source?: string;
}) {
    if (readFailed(query)) return <RetryNotice query={query} source={source} />;
    return query.isPending ? <LoadingState label={label} /> : null;
}
