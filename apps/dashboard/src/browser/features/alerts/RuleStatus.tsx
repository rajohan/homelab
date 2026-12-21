import type { MonitoringRule } from "@homelab/contracts/alerts";
import { Badge } from "@homelab/ui";

import { monitoringState } from "./monitoringState";

const badges = {
    unknown: <Badge tone="warning">Unknown</Badge>,
    error: <Badge tone="danger">Evaluation failed</Badge>,
    firing: <Badge tone="danger">Firing</Badge>,
    pending: <Badge tone="warning">Pending</Badge>,
    inactive: <Badge tone="positive">Normal</Badge>,
    heartbeat: <Badge tone="positive">Heartbeat</Badge>,
    missing: <Badge tone="danger">No heartbeat</Badge>,
};

/**
 * Prioritize evaluator failures and stale data over the last alert expression result.
 * @returns A semantic status badge, never healthy solely because an old rule was inactive.
 */
export function RuleStatus({
    rule,
    stale,
}: {
    readonly rule: MonitoringRule;
    readonly stale: boolean;
}) {
    return badges[monitoringState(rule, stale)];
}
