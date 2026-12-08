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

/** The Logs page keeps its whole selection in the address so a view can be linked. */
export const logLocation = v.object({
    host: v.optional(v.pipe(v.string(), v.regex(/^[a-z0-9-]{1,63}$/iu))),
    service: v.optional(v.pipe(v.string(), v.regex(/^[a-z0-9._-]{1,100}$/iu))),
    severity: v.optional(v.picklist(logSeverities)),
    range: v.optional(v.picklist(logRanges)),
    q: v.optional(v.pipe(v.string(), v.maxLength(160))),
    field: v.optional(v.picklist(logIdentifiers)),
    value: v.optional(v.pipe(v.string(), v.regex(/^[\w.:-]{1,160}$/u))),
});

export type LogLocation = v.InferOutput<typeof logLocation>;
