import { type MiraTask } from "@homelab/contracts/mira";
import {
    Button,
    ErrorNotice,
    FilterBar,
    LoadingState,
    Modal,
    PageHeader,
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
    const [editing, setEditing] = useState<MiraTask | "new">();
    const close = () => {
        setCommentOn(undefined);
        setEditing(undefined);
        if (number) void navigate({ search: {}, replace: true, resetScroll: false });
    };
    return (
        <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-4">
            <PageHeader
                icon={ListTodo}
                actions={
                    <Button
                        icon={Plus}
                        onClick={() => {
                            setEditing("new");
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
            {editing && (editing === "new" || editing.number === number) ? (
                <TaskEditor
                    task={editing === "new" ? undefined : editing}
                    onClose={close}
                />
            ) : (
                number &&
                (linked.data ? (
                    <TaskDetail
                        key={linked.data.id}
                        task={linked.data}
                        comment={commentOn === number}
                        onClose={close}
                        onEdit={setEditing}
                    />
                ) : (
                    <Modal title={"Task #" + number} onClose={close}>
                        {linked.isPending && <LoadingState label="Opening task…" />}
                        {linked.isError && <ErrorNotice error={linked.error} />}
                        {linked.isSuccess && (
                            <p className="text-sm text-primary-300">
                                This task is no longer available.
                            </p>
                        )}
                    </Modal>
                ))
            )}
        </div>
    );
}
