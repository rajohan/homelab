import type { ToolContracts } from "@homelab/contracts/generated/tools";

type Outcome = NonNullable<ToolContracts["mira_reports_read"]["output"]["outcome"]>;

/** Keep execution labels identical in the report filter, history and detail. */
export const reportOutcomes = {
    completed: "Completed",
    running: "Running",
    queued: "Queued",
    interrupted: "Interrupted",
    failed: "Failed",
    needs_attention: "Needs attention",
} satisfies Record<Outcome, string>;

export const outcomeOptions = (Object.keys(reportOutcomes) as Outcome[]).map((value) => ({
    value,
    label: reportOutcomes[value],
}));
