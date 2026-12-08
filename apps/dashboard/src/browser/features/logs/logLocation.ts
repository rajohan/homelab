import * as v from "valibot";

export const logRanges = ["15m", "1h", "6h", "24h", "7d"] as const;
export const logSeverities = ["all", "warnings", "errors"] as const;
export const logIdentifiers = [
    "requestId",
    "jobId",
    "runId",
    "action",
    "outcome",
    "operation",
    "sqlstate",
] as const;

/**
 * The Logs page keeps its filters in the address so a view can be linked. The search text
 * stays out of it: it may be something sensitive and would remain in the browser history.
 */
export const logLocation = v.object({
    host: v.optional(v.pipe(v.string(), v.regex(/^[a-z0-9-]{1,63}$/iu))),
    service: v.optional(v.pipe(v.string(), v.regex(/^[a-z0-9._-]{1,100}$/iu))),
    severity: v.optional(v.picklist(logSeverities)),
    range: v.optional(v.picklist(logRanges)),
    field: v.optional(v.picklist(logIdentifiers)),
    value: v.optional(v.pipe(v.string(), v.regex(/^[\w.:-]{1,160}$/u))),
});

export type LogLocation = v.InferOutput<typeof logLocation>;
