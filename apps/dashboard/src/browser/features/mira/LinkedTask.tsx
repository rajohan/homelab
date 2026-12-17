import { EmptyState, Inspector, QueryStatus } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ListTodo } from "lucide-react";

import { taskByNumber } from "./taskByNumber";
import { TaskDetail } from "./TaskDetail";
import { useTaskProgress } from "./useTaskProgress";

/** Reuse the board's task lookup, including missing records and local progress drafts.
 * @param props - Public task number and return action in the caller's context.
 * @returns One task without starting any board queries.
 */
export function LinkedTask({
    number,
    comment = false,
    triggerId,
    onClose,
}: {
    readonly number: number | undefined;
    readonly comment?: boolean;
    readonly triggerId?: string | undefined;
    readonly onClose: () => void;
}) {
    const linked = useQuery({
        ...taskByNumber(number ?? 0),
        enabled: number !== undefined,
    });

    const composer = useTaskProgress(linked.data?.id);
    if (!number) return null;
    return linked.data ? (
        <TaskDetail
            composerState={composer}
            key={linked.data.id}
            task={linked.data}
            comment={comment}
            triggerId={triggerId}
            onClose={onClose}
        />
    ) : (
        <Inspector
            icon={ListTodo}
            triggerId={triggerId}
            title={"Task #" + number}
            onClose={onClose}
        >
            <QueryStatus query={linked} label="Opening task…" />
            {linked.isSuccess && (
                <EmptyState message="This task is no longer available." />
            )}
        </Inspector>
    );
}
