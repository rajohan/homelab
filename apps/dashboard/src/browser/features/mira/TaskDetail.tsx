import { miraProgressMaxLength, type MiraTask } from "@homelab/contracts/mira";
import {
    ActionGroup,
    Badge,
    Button,
    buttonStyles,
    ConfirmDialog,
    DetailFacts,
    DetailSection,
    EmptyState,
    ErrorNotice,
    InfiniteScrollTrigger,
    Inspector,
    listContinuation,
    Markdown,
    Notice,
    QueryStatus,
    readFailed,
    RecordActions,
    Timestamp,
} from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import {
    Activity,
    CalendarDays,
    FileText,
    Flag,
    ListChecks,
    ListTodo,
    MessageSquare,
    Pencil,
    Plus,
    UserRound,
} from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { namedAgent } from "./agentAppearance";
import { AgentLabel } from "./AgentLabel";
import { DashboardMarkdownField } from "./DashboardMarkdownField";
import { GitPanel } from "./GitPanel";
import { SourceTaskRefresh } from "./SourceTaskRefresh";
import { miraStatusTone } from "./statusTone";
import { TaskComments } from "./TaskComments";
import { TaskEditor } from "./TaskEditor";
import { TaskExecution } from "./TaskExecution";
import { taskOwner, taskPriorityTone, taskStates } from "./taskPresentation";
import { TaskRunDialog } from "./TaskRunDialog";
import { useAgents } from "./useAgents";
import type { useTaskProgress } from "./useTaskProgress";

/**
 * Inspect task requirements and attributed progress without inventing execution state.
 * @returns Task details, linked conversation and versioned progress comments.
 */
export function TaskDetail({
    task: initialTask,
    returnTo = "board",
    composerState,
    comment = false,
    triggerId,
    onClose,
}: {
    readonly task: MiraTask;
    readonly returnTo?: "board" | "chat";
    readonly composerState: ReturnType<typeof useTaskProgress>;
    readonly comment?: boolean;
    readonly triggerId?: string | undefined;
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
    const { text: progress, update: setProgress, pending, error, submit } = composerState;
    const [editing, setEditing] = useState<MiraTask>();
    const [deleting, setDeleting] = useState<number>();
    const [starting, setStarting] = useState<MiraTask>();
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "task", task.id, "progress"],
        initialPageParam: undefined as string | undefined,
        refetchInterval: 5000,
        queryFn: ({ pageParam, signal }) =>
            api.mira.tasks.progress.query(
                {
                    id: task.id,
                    ...(pageParam ? { before: pageParam } : {}),
                },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
    });
    const profiles = useAgents(
        Boolean(
            task.agentName ||
            query.data?.pages.some((page) => page.rows.some((entry) => entry.agent))
        )
    );
    const owner = taskOwner(task);
    const canAddProgress =
        !pending && Boolean(progress.trim()) && progress.length <= miraProgressMaxLength;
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
    const unavailable = readFailed(current);
    const changed = unavailable || task.version !== deleting;
    const done = task.status === "done";
    const composer = (
        <form
            className="space-y-3"
            onSubmit={(event) => {
                event.preventDefault();
                if (canAddProgress) submit();
            }}
        >
            <DashboardMarkdownField
                label={comment ? "Add comment" : "Add progress"}
                focusOnOpen={comment}
                hideLabel
                value={progress}
                maxLength={miraProgressMaxLength}
                required
                disabled={pending}
                onChange={setProgress}
            />
            {error && <ErrorNotice error={error} />}
            <ActionGroup>
                <Button
                    icon={Plus}
                    type="submit"
                    disabled={!canAddProgress}
                    busy={pending}
                >
                    {comment ? "Add comment" : "Add progress"}
                </Button>
            </ActionGroup>
        </form>
    );
    const progressSection = (
        <DetailSection framed={false} icon={Activity} title="Progress">
            {comment && composer}
            {!query.isFetchNextPageError && (
                <QueryStatus query={query} label="Loading progress…" />
            )}
            {query.isSuccess && !query.data.pages[0]?.rows.length && (
                <EmptyState message="No progress recorded." />
            )}
            <TaskComments
                key={task.id}
                id={task.id}
                notes={query.data?.pages.flatMap((page) => page.rows) ?? []}
                agents={profiles.data}
                disabled={unavailable || query.isRefetchError}
            />
            <InfiniteScrollTrigger
                itemCount={query.data?.pages.length ?? 0}
                {...listContinuation(query, "Loading older progress…", "next")}
            />

            {!comment && composer}
        </DetailSection>
    );
    return (
        <Inspector
            compactTitle="Task"
            returnTo={returnTo}
            triggerId={triggerId}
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
                <QueryStatus query={current} label="Loading task…" source="Task" />
                {comment && progressSection}
                <DetailSection framed={false} icon={FileText} title="Description">
                    <Markdown externalImages={externalImages}>
                        {task.description || "No description."}
                    </Markdown>
                </DetailSection>
                {task.completionCriteria && (
                    <DetailSection
                        framed={false}
                        icon={ListChecks}
                        title="Completion criteria"
                    >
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
                                icon: UserRound,
                                value: (
                                    <AgentLabel
                                        agent={
                                            task.assignee === "operator"
                                                ? "operator"
                                                : namedAgent(owner, profiles.data)
                                        }
                                    >
                                        {owner}
                                    </AgentLabel>
                                ),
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
                                    <Timestamp value={task.dueAt} />
                                ) : (
                                    <span className="font-normal text-primary-400">
                                        No due date
                                    </span>
                                ),
                            },
                        ]}
                    />
                    <RecordActions
                        deleteLabel="Delete task"
                        onDelete={() => setDeleting(task.version)}
                        deleteDisabled={unavailable || pending}
                    >
                        {task.conversationId && (
                            <Link
                                to="/mira/$conversationId"
                                params={{ conversationId: task.conversationId }}
                                className={buttonStyles({ variant: "secondary" })}
                            >
                                <MessageSquare size={16} aria-hidden="true" />
                                <span className="@max-[18rem]/record:sr-only">
                                    Open chat
                                </span>
                            </Link>
                        )}
                        <Button
                            icon={Pencil}
                            onClick={() => setEditing(task)}
                            disabled={unavailable || pending}
                        >
                            Edit task
                        </Button>
                    </RecordActions>
                </DetailSection>
                {current.isSuccess && !done && task.assignee === "mira" && (
                    <SourceTaskRefresh id={task.id} taskVersion={task.version} />
                )}

                <GitPanel
                    key={task.id}
                    target={{ kind: "task", id: task.id }}
                    work={(link) => (
                        <TaskExecution
                            link={link}
                            id={task.id}
                            version={current.isSuccess ? task.version : undefined}
                            canStart={
                                task.assignee === "mira" &&
                                !done &&
                                task.status !== "blocked"
                            }
                            onStart={() => setStarting(task)}
                        />
                    )}
                    active={task.status === "in_progress"}
                    readOnly={unavailable}
                />
                {!comment && progressSection}
            </div>
            {editing && (
                <TaskEditor task={editing} onClose={() => setEditing(undefined)} />
            )}
            {deleting !== undefined && (
                <ConfirmDialog
                    title={`Delete task #${task.number}?`}
                    description="Remove task content and progress. Historical runs retain an audit reference."
                    onClose={() => setDeleting(undefined)}
                    confirmLabel="Delete task"
                    confirmDisabled={changed}
                    onConfirm={async () => {
                        if (changed) return;
                        await remove.mutateAsync(deleting);
                        setProgress("");
                        onClose();
                    }}
                >
                    {changed && (
                        <Notice tone="warning">
                            {unavailable
                                ? "Unable to verify this task. Cancel and try again."
                                : "This task changed. Cancel and review it again."}
                        </Notice>
                    )}
                </ConfirmDialog>
            )}
        </Inspector>
    );
}
