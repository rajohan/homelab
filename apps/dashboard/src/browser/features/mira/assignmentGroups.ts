import type { AssignmentRow } from "./AssignmentItem";

/** Keep the freshest copy of each parent when it is also needed on an older
 * page. A flow follows its current step, even when its first worker finished.
 * @param live - Latest assignments and all work still running.
 * @param older - Any additional board pages in descending order.
 * @returns Unique assignments in display order with their effective status.
 */
export function assignmentGroups(
    live: readonly AssignmentRow[],
    older: readonly AssignmentRow[]
) {
    const seen = new Set<string>();
    const rows: AssignmentRow[] = [];
    for (const row of [...live, ...older]) {
        if (seen.has(row.conversationId)) continue;
        seen.add(row.conversationId);
        const { flow } = row;
        if (!flow) {
            rows.push(row);
            continue;
        }
        let state: AssignmentRow["state"] = "running";
        if (flow.state === "completed" || flow.state === "interrupted")
            state = flow.state;
        if (flow.state === "blocked") state = "needs_attention";
        rows.push({ ...row, state, agent: flow.name });
    }
    return rows;
}
