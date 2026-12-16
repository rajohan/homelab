import { buttonStyles, Notice, RefreshButton } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ListTodo, MessageSquare } from "lucide-react";
import { useRef } from "react";

import { api } from "../../api/client";
import { RelatedLink } from "../../layout/RelatedLink";

/** Show which task was created or reused and open its conversation once the scheduler links it.
 * @returns A live confirmation with a direct link to the preparation task.
 */
export function SourcePreparationResult({
    task,
}: {
    readonly task: { id: string; number: number; created: boolean };
}) {
    const taskLink = useRef<HTMLAnchorElement>(null);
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
    const current = detail.isError ? undefined : detail.data;
    const conversationId = current?.conversationId;
    return (
        <Notice tone={detail.isError ? "warning" : "positive"}>
            <span className="flex min-w-0 flex-wrap items-center justify-between gap-x-4 gap-y-2">
                <span className="min-w-0 flex-1 basis-52">
                    <strong className="block">
                        Task #{task.number} {task.created ? "created" : "already exists"}
                    </strong>
                    {detail.isError && (
                        <span className="block">Task details unavailable.</span>
                    )}
                    {current && (
                        <span className="block wrap-anywhere text-primary-200">
                            {current.title}
                        </span>
                    )}
                </span>
                <span className="flex flex-wrap items-center gap-2">
                    <RelatedLink
                        ref={taskLink}
                        detail={{ kind: "task", id: task.number }}
                        className={buttonStyles({ variant: "secondary", size: "sm" })}
                    >
                        <ListTodo size={16} aria-hidden="true" />
                        Open task
                    </RelatedLink>
                    {detail.isError && (
                        <RefreshButton
                            size="sm"
                            pending={detail.isFetching}
                            onClick={() => {
                                // The retry button disappears when the details return.
                                taskLink.current?.focus({ preventScroll: true });
                                void detail.refetch();
                            }}
                        >
                            Retry details
                        </RefreshButton>
                    )}
                    {conversationId && (
                        <Link
                            to="/mira/$conversationId"
                            params={{ conversationId }}
                            className={buttonStyles({ variant: "secondary", size: "sm" })}
                        >
                            <MessageSquare size={16} aria-hidden="true" />
                            Open chat
                        </Link>
                    )}
                </span>
            </span>
        </Notice>
    );
}
