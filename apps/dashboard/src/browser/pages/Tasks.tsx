import { type MiraTask } from "@homelab/contracts/mira";
import {
    Button,
    EmptyState,
    FilterBar,
    Inspector,
    PageHeader,
    QueryStatus,
    SearchInput,
    Select,
} from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { ListTodo, Plus, Users } from "lucide-react";
import { useState } from "react";
import * as v from "valibot";

import { TaskBoard } from "../features/mira/TaskBoard";
import { taskByNumber, taskLocation } from "../features/mira/taskByNumber";
import { TaskDetail } from "../features/mira/TaskDetail";
import { TaskEditor } from "../features/mira/TaskEditor";
import { useTaskColumn } from "../features/mira/useTaskColumn";
import { useTaskProgress } from "../features/mira/useTaskProgress";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

/**
 * Restore Mira's task board with independent state columns and shared responsive controls.
 * @returns Tasks, ownership filters, requirements and attributed progress.
 */
export function Tasks() {
    const [search, setSearch] = useState("");
    const [assignee, setAssignee] = useState<MiraTask["assignee"] | "all">("all");
    const columns = {
        todo: useTaskColumn("todo", search, assignee),
        in_progress: useTaskColumn("in_progress", search, assignee),
        blocked: useTaskColumn("blocked", search, assignee),
        done: useTaskColumn("done", search, assignee),
    };
    const { task: number } = v.parse(taskLocation, useSearch({ from: "/tasks" }));
    useLinkedDialogFocus(number, "task");
    const navigate = useNavigate({ from: "/tasks" });
    const client = useQueryClient();
    const linked = useQuery({
        ...taskByNumber(number ?? 0),
        enabled: number !== undefined,
    });
    const [commentOn, setCommentOn] = useState<number>();
    const composer = useTaskProgress(linked.data?.id);
    const [creating, setCreating] = useState(false);
    const close = () => {
        setCommentOn(undefined);
        if (number) void navigate({ search: {}, replace: true, resetScroll: false });
    };
    return (
        <div className="flex min-w-0 flex-auto flex-col space-y-4">
            <PageHeader
                icon={ListTodo}
                actions={
                    <Button
                        icon={Plus}
                        onClick={() => {
                            setCreating(true);
                        }}
                    >
                        New task
                    </Button>
                }
                title="Tasks"
            />
            <FilterBar
                search={
                    <SearchInput
                        label="Search tasks"
                        placeholder="Search #, text or label…"
                        value={search}
                        onChange={setSearch}
                        maxLength={160}
                    />
                }
            >
                <Select
                    label="Filter by assignee"
                    icon={Users}
                    value={assignee}
                    onChange={setAssignee}
                    options={[
                        { value: "all", label: "All assignees" },
                        { value: "mira", label: "Mira and specialists" },
                        { value: "operator", label: "You" },
                    ]}
                />
            </FilterBar>
            <TaskBoard
                columns={columns}
                search={search}
                assignee={assignee}
                onComment={(target) => {
                    setCommentOn(target);
                    void navigate({ search: { task: target }, resetScroll: false });
                }}
                onSelect={(task) => {
                    setCommentOn(undefined);
                    client.setQueryData(taskByNumber(task.number).queryKey, task);
                    void navigate({
                        search: { task: task.number },
                        resetScroll: false,
                    });
                }}
            />
            {creating && <TaskEditor onClose={() => setCreating(false)} />}
            {number &&
                (linked.data ? (
                    <TaskDetail
                        composerState={composer}
                        key={linked.data.id}
                        task={linked.data}
                        comment={commentOn === number}
                        onClose={close}
                    />
                ) : (
                    <Inspector icon={ListTodo} title={"Task #" + number} onClose={close}>
                        <QueryStatus query={linked} label="Opening task…" />
                        {linked.isSuccess && (
                            <EmptyState message="This task is no longer available." />
                        )}
                    </Inspector>
                ))}
        </div>
    );
}
