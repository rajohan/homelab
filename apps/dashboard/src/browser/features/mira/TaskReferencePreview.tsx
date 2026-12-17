import { Badge } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { taskByNumber } from "./taskByNumber";
import { taskOwner, taskStates } from "./taskPresentation";

/** Summarize the owned task referenced in a Markdown document.
 * @returns Its title, status and assignment, or an explicit loading or unavailable state.
 */
export function TaskReferencePreview({ number }: { number: number }) {
    const query = useQuery(taskByNumber(number));
    const task = query.data;
    return (
        <>
            <p className="flex flex-wrap items-center gap-2 font-medium">
                Task #{number}
                {query.isError && task && <Badge tone="warning">Stale</Badge>}
            </p>
            {task ? (
                <>
                    <p className="wrap-anywhere">{task.title}</p>
                    <p className="text-xs text-primary-300">
                        {taskStates[task.status].title} · {task.priority} ·{" "}
                        {taskOwner(task)}
                    </p>
                </>
            ) : (
                <p className="text-primary-300">
                    {query.isPending && "Loading task…"}
                    {query.isError && "Could not load task."}
                    {query.isSuccess && "Task unavailable."}
                </p>
            )}
        </>
    );
}
