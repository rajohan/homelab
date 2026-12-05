import type { ToolContracts } from "./generated/tools";

export type UpdateItem = ToolContracts["ops_updates_plan"]["unpagedOutput"]["item"];
export type UpdateControl = NonNullable<
    ToolContracts["ops_updates_batchPlan"]["unpagedOutput"]["entries"][number]["control"]
>;
export type UpdatePolicy = ToolContracts["ops_updates_policies"]["unpagedOutput"][number];
export type UpdatePolicyGroupInput = ToolContracts["ops_updates_policyGroup"]["input"];

/**
 * Decide which targets a confirmed group change will write, including old consent.
 * @param policy - Effective policy and whether its stored recipe has changed.
 * @param enabled - Requested state for the current recipe.
 * @returns Whether the target must be listed for confirmation and saved.
 */
export function updatePolicyNeedsChange(policy: UpdatePolicy, enabled: boolean): boolean {
    return policy.configurationChanged || policy.enabled !== enabled;
}
