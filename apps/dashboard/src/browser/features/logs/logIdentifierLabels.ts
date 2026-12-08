import type { logIdentifiers } from "./logLocation";

/** The operator-facing name of each identifier a log event can carry. */
export const logIdentifierLabels: Record<(typeof logIdentifiers)[number], string> = {
    requestId: "Request",
    jobId: "Job",
    runId: "Mira run",
    action: "Action",
    outcome: "Outcome",
    operation: "Operation",
    sqlstate: "SQLSTATE",
};

/** The location key for each identifier as Loki stores it. */
export const logIdentifierKeys: Record<string, (typeof logIdentifiers)[number]> = {
    request_id: "requestId",
    job_id: "jobId",
    run_id: "runId",
    action: "action",
    outcome: "outcome",
    operation: "operation",
    sqlstate: "sqlstate",
};
