/** Shared operator-facing names for flow summaries and individual visits. */
export const flowLabels = {
    pending: "Pending",
    working: "Working",
    reviewing: "Reviewing",
    changes: "Changes requested",
    completed: "Completed",
    blocked: "Needs attention",
    interrupted: "Interrupted",
};

/** Pick a consistent text color for one specialist step.
 * @param state - Its recorded state, including stalled and interrupted work.
 * @returns The corresponding semantic foreground class.
 */
export function flowTone(state: keyof typeof flowLabels) {
    if (state === "completed") return "text-green-300";
    if (state === "pending") return "";
    if (state === "working" || state === "reviewing") return "text-accent-300";
    return "text-amber-300";
}
