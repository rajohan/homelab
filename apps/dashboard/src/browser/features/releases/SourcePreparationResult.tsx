import { buttonStyles, SuccessNotice } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { CircleCheck } from "lucide-react";

import { api } from "../../api/client";

/** Show which task was created or reused and open its conversation once the scheduler links it.
 * @returns A live confirmation with a direct link to the preparation task.
 */
export function SourcePreparationResult({
    task,
}: {
    readonly task: { id: string; number: number; created: boolean };
}) {
    const detail = useQuery({
        queryKey: ["operations", "mira", "task", task.id, "detail"],
        queryFn: ({ signal }) => api.mira.tasks.read.query({ id: task.id }, { signal }),
        refetchInterval: ({ state }) =>
            state.status !== "error" &&
            !state.data?.conversationId &&
            state.data?.autoStart &&
            state.data.status === "todo"
                ? 5000
                : false,
    });
    const conversationId = detail.data?.conversationId;
    return (
        <SuccessNotice>
            <span className="flex min-w-0 flex-wrap items-center justify-between gap-x-4 gap-y-2">
                <span className="flex min-w-0 flex-1 basis-52 items-start gap-2.5">
                    <CircleCheck aria-hidden="true" className="mt-0.5 size-4 shrink-0" />
                    <span className="min-w-0">
                        <strong className="block">
                            Task #{task.number}{" "}
                            {task.created ? "created" : "already exists"}
                        </strong>
                        {detail.data && (
                            <span className="block wrap-anywhere text-primary-200">
                                {detail.data.title}
                            </span>
                        )}
                    </span>
                </span>
                <span className="flex flex-wrap items-center gap-2">
                    <Link
                        to="/tasks"
                        search={{ task: task.number }}
                        className={buttonStyles({ variant: "secondary", size: "sm" })}
                    >
                        Open task
                    </Link>
                    {conversationId && (
                        <Link
                            to="/mira/$conversationId"
                            params={{ conversationId }}
                            className={buttonStyles({ variant: "secondary", size: "sm" })}
                        >
                            Open chat
                        </Link>
                    )}
                </span>
            </span>
        </SuccessNotice>
    );
}
