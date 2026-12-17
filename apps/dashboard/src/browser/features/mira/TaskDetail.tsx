import { miraProgressMaxLength, type MiraTask } from "@homelab/contracts/mira";
import {
    ActionGroup,
    Badge,
    Button,
    buttonStyles,
    ConfirmDialog,
    DetailFacts,
    DetailSection,
    ErrorNotice,
    formatDateTime,
    InfiniteScrollTrigger,
    Inspector,
    LoadingState,
    Markdown,
} from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import {
    Activity,
    Bot,
    CalendarDays,
    FileText,
    Flag,
    ListChecks,
    ListTodo,
    MessageSquare,
    Pencil,
    Plus,
    Trash2,
    UserRound,
} from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { DashboardMarkdownField } from "./DashboardMarkdownField";
import { SourceTaskRefresh } from "./SourceTaskRefresh";
import { miraStatusTone } from "./statusTone";
import { TaskExecution } from "./TaskExecution";
import { taskOwner, taskPriorityTone, taskStates } from "./taskPresentation";
import { TaskRunDialog } from "./TaskRunDialog";

function progressSource(actor: string) {
    if (actor === "system:review" || actor.startsWith("system:jobs:")) return "Homelab";
    if (actor.startsWith("automation:")) return "Automation";
    if (actor === "mira:scheduler") return "Scheduler";
    return actor.startsWith("mira:") ? "Agent" : "Unknown";
}

/**
 * Inspect task requirements and attributed progress without inventing execution state.
 * @returns Task details, linked conversation and an append-only progress composer.
 */
export function TaskDetail({
    task: initialTask,
    comment = false,
    onEdit,
    onClose,
}: {
    readonly task: MiraTask;
    readonly comment?: boolean;
    readonly onEdit: (task: MiraTask) => void;
    readonly onClose: () => void;
}) {
    const navigate = useNavigate();
    const current = useQuery({
        queryKey: ["operations", "mira", "task", initialTask.id, "detail"],
        queryFn: ({ signal }) =>
            api.mira.tasks.read.query({ id: initialTask.id }, { signal }),
        refetchInterval: 5000,
    });
    const task = current.data ?? initialTask;
    // Mira and automations can write these fields, so their images wait for the operator.
    const externalImages = task.operatorAuthored === true ? "show" : "ask";
    const [progress, setProgress] = useState("");
    const [deleting, setDeleting] = useState<number>();
    const [starting, setStarting] = useState<MiraTask>();
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "task", task.id, "progress"],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam }) =>
            api.mira.tasks.progress.query({
                id: task.id,
                ...(pageParam ? { before: pageParam } : {}),
            }),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
    });
    const add = useOperation(
        () => api.mira.tasks.addProgress.mutate({ taskId: task.id, text: progress }),
        () => setProgress("")
    );
    const canAddProgress =
        !add.isPending &&
        Boolean(progress.trim()) &&
        progress.length <= miraProgressMaxLength;
    const remove = useOperation((version: number) =>
        api.mira.tasks.delete.mutate({ id: task.id, version })
    );
    if (starting)
        return (
            <TaskRunDialog
                id={starting.id}
                title={starting.title}
                version={starting.version}
                onClose={() => setStarting(undefined)}
                onStarted={(conversationId) => {
                    onClose();
                    void navigate({
                        to: "/mira/$conversationId",
                        params: { conversationId },
                    });
                }}
            />
        );
    if (deleting !== undefined)
        return (
            <ConfirmDialog
                title={`Delete task #${task.number}?`}
                description="Remove task content and progress. Historical runs retain an audit reference."
                onClose={() => setDeleting(undefined)}
                confirmLabel="Delete task"
                onConfirm={async () => {
                    await remove.mutateAsync(deleting);
                    onClose();
                }}
            />
        );
    const done = task.status === "done";
    const composer = (
        <form
            className="space-y-3"
            onSubmit={(event) => {
                event.preventDefault();
                if (canAddProgress) add.mutate(undefined);
            }}
        >
            <DashboardMarkdownField
                label={comment ? "Add comment" : "Add progress"}
                focusOnOpen={comment}
                hideLabel
                value={progress}
                maxLength={miraProgressMaxLength}
                required
                disabled={add.isPending}
                onChange={setProgress}
            />
            {add.error && <ErrorNotice error={add.error} />}
            <ActionGroup stretch={false}>
                <Button
                    icon={Plus}
                    type="submit"
                    disabled={!canAddProgress}
                    busy={add.isPending}
                >
                    {comment ? "Add comment" : "Add progress"}
                </Button>
            </ActionGroup>
        </form>
    );
    const progressSection = (
        <DetailSection icon={Activity} title={done ? "Latest progress" : "Progress"}>
            {comment && composer}
            {query.isPending && <LoadingState label="Loading progress…" />}
            {done && query.isSuccess && !query.data.pages[0]?.rows.length && (
                <p className="text-sm text-primary-400">No progress recorded.</p>
            )}
            {query.data?.pages
                .flatMap((page) => page.rows)
                .map((entry) => (
                    <article
                        key={entry.id}
                        className="space-y-2 border-b border-primary-700 pb-3"
                    >
                        <p className="text-xs wrap-anywhere text-primary-400">
                            {entry.agent && (
                                <Bot
                                    size={14}
                                    className="mr-1 inline"
                                    aria-label="Agent"
                                />
                            )}
                            {entry.operatorAuthored
                                ? "You"
                                : (entry.agent ?? progressSource(entry.actor))}{" "}
                            · {formatDateTime(entry.createdAt)}
                        </p>
                        <Markdown
                            externalImages={entry.operatorAuthored ? "show" : "ask"}
                        >
                            {entry.content}
                        </Markdown>
                    </article>
                ))}
            <InfiniteScrollTrigger
                itemCount={query.data?.pages.length ?? 0}
                hasMore={query.hasNextPage}
                loading={query.isFetchingNextPage}
                refreshing={query.isRefetching}
                error={query.isError ? query.error : undefined}
                onLoadMore={() =>
                    void (query.isRefetchError ? query.refetch() : query.fetchNextPage())
                }
            />

            {!comment && composer}
        </DetailSection>
    );
    return (
        <Inspector
            title={`#${task.number} ${task.title}`}
            titleAccessory={
                <>
                    <Badge tone={miraStatusTone(task.status)}>
                        {taskStates[task.status].title}
                    </Badge>
                    {task.autoStart && <Badge tone="info">Auto start</Badge>}
                </>
            }
            onClose={onClose}
        >
            <div className="space-y-4">
                {current.error && <ErrorNotice error={current.error} />}
                {(done || comment) && progressSection}
                <DetailSection icon={FileText} title="Description">
                    <Markdown externalImages={externalImages}>
                        {task.description || "No description."}
                    </Markdown>
                </DetailSection>
                {task.completionCriteria && (
                    <DetailSection icon={ListChecks} title="Completion criteria">
                        <Markdown externalImages={externalImages}>
                            {task.completionCriteria}
                        </Markdown>
                    </DetailSection>
                )}
                <DetailSection
                    icon={ListTodo}
                    title="Task details"
                    actions={
                        task.labels.length > 0 && (
                            <ul
                                aria-label="Task labels"
                                className="flex max-w-full min-w-0 flex-wrap items-center gap-1.5"
                            >
                                {task.labels.map((label, index) => (
                                    <li
                                        key={index + ":" + label}
                                        className="max-w-full min-w-0"
                                    >
                                        <Badge>{label}</Badge>
                                    </li>
                                ))}
                            </ul>
                        )
                    }
                >
                    <DetailFacts
                        layout="properties"
                        items={[
                            {
                                label: "Assigned to",
                                icon: task.assignee === "mira" ? Bot : UserRound,
                                value: taskOwner(task),
                            },
                            {
                                label: "Priority",
                                icon: Flag,
                                value:
                                    taskPriorityTone(task.priority) === "neutral" ? (
                                        <span className="capitalize">
                                            {task.priority}
                                        </span>
                                    ) : (
                                        <Badge
                                            tone={taskPriorityTone(task.priority)}
                                            className="capitalize"
                                        >
                                            {task.priority}
                                        </Badge>
                                    ),
                            },
                            {
                                label: "Due date",
                                icon: CalendarDays,
                                value: task.dueAt ? (
                                    <time dateTime={task.dueAt}>
                                        {formatDateTime(task.dueAt)}
                                    </time>
                                ) : (
                                    <span className="font-normal text-primary-400">
                                        No due date
                                    </span>
                                ),
                            },
                        ]}
                    />
                    <ActionGroup className="pt-1">
                        {task.conversationId && (
                            <Link
                                to="/mira/$conversationId"
                                params={{ conversationId: task.conversationId }}
                                className={buttonStyles({ variant: "secondary" })}
                            >
                                <MessageSquare size={16} aria-hidden="true" />
                                Open conversation
                            </Link>
                        )}
                        <Button
                            variant="primary"
                            onClick={() => onEdit(task)}
                            disabled={current.isError}
                        >
                            <Pencil size={16} aria-hidden="true" />
                            Edit task
                        </Button>
                    </ActionGroup>
                </DetailSection>
                {current.isSuccess && !done && task.assignee === "mira" && (
                    <SourceTaskRefresh id={task.id} taskVersion={task.version} />
                )}
                <TaskExecution
                    link={null}
                    id={task.id}
                    version={current.isSuccess ? task.version : undefined}
                    canStart={
                        task.assignee === "mira" && !done && task.status !== "blocked"
                    }
                    onStart={() => setStarting(task)}
                />

                {!done && !comment && progressSection}
                <details className="rounded-lg border border-primary-700 p-3">
                    <summary className="cursor-pointer text-sm text-primary-300 focus-visible:outline-2 focus-visible:outline-accent-300">
                        More actions
                    </summary>
                    <div className="mt-3">
                        <Button
                            variant="danger"
                            onClick={() => setDeleting(task.version)}
                            disabled={current.isError}
                        >
                            <Trash2 size={16} aria-hidden="true" />
                            Delete task
                        </Button>
                    </div>
                </details>
            </div>
        </Inspector>
    );
}
