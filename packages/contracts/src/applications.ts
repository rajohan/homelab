import type { ToolContracts } from "./generated/tools";

export type ApplicationIntent = ToolContracts["ops_applications_request"]["input"];
type ApplicationOperation = ApplicationIntent["operation"];
export type ApplicationSelection = ApplicationIntent["selection"];
type Inventory = NonNullable<
    ToolContracts["ops_applications_inventory"]["unpagedOutput"]["inventory"]
>;
export type ManagedApplication = Inventory["hosts"][number]["applications"][number];

/**
 * Select meaningful lifecycle actions from observed container states.
 * @param states - All states in the selected container or Compose project.
 * @returns Actions in display order; mixed projects can start stopped members or stop running ones.
 */
export function availableApplicationOperations(
    states: readonly string[]
): readonly ApplicationOperation[] {
    const operations: ApplicationOperation[] = [];
    if (states.some((state) => ["created", "exited"].includes(state)))
        operations.push("start");
    if (states.some((state) => ["running", "restarting"].includes(state)))
        operations.push("restart");
    if (states.some((state) => ["running", "restarting", "paused"].includes(state)))
        operations.push("stop");
    return operations;
}
