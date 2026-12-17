import { type MiraTask } from "@homelab/contracts/mira";
import { Button, FilterBar, PageHeader, Select } from "@homelab/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { ListTodo, Plus, Users } from "lucide-react";
import { useState } from "react";
import * as v from "valibot";

import { LinkedTask } from "../features/mira/LinkedTask";
import { TaskBoard } from "../features/mira/TaskBoard";
import { taskByNumber, taskLocation } from "../features/mira/taskByNumber";
import { TaskEditor } from "../features/mira/TaskEditor";
import { useTaskColumn } from "../features/mira/useTaskColumn";
import { choice } from "../features/operator/savedViews";
import { ViewSearch } from "../features/operator/ViewSearch";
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
    const [commentOn, setCommentOn] = useState<number>();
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
                    <ViewSearch
                        views={{
                            section: "tasks",
                            choices: {
                                assignee: choice(
                                    assignee,
                                    ["all", "mira", "operator"],
                                    setAssignee
                                ),
                            },
                        }}
                        label="Search tasks"
                        placeholder="ID, text or label…"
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
            <LinkedTask
                number={number}
                triggerId={number ? "task-" + number : undefined}
                comment={commentOn === number}
                onClose={close}
            />
        </div>
    );
}
