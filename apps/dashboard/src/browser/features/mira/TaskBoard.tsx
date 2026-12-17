import { type MiraTask, miraTaskStates } from "@homelab/contracts/mira";
import { ErrorNotice, Toast, type ToastMessage } from "@homelab/ui";
import { MessageSquarePlus } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MoveSurface } from "./MoveSurface";
import { TaskColumn } from "./TaskColumn";
import { taskMoveForDrop, TaskProfiles } from "./taskPresentation";
import { useAgents } from "./useAgents";
import type { useTaskColumn } from "./useTaskColumn";

/**
 * Move tasks across independently paginated columns with conflict-safe server updates.
 * @returns A pointer, touch and keyboard board with visible mutation failures.
 */
export function TaskBoard({
    columns,
    search,
    assignee,
    onSelect,
    onComment,
}: {
    readonly columns: Record<MiraTask["status"], ReturnType<typeof useTaskColumn>>;
    readonly search: string;
    readonly assignee: MiraTask["assignee"] | "all";
    readonly onComment: (number: number) => void;
    readonly onSelect: (task: MiraTask) => void;
}) {
    const profiles = useAgents(assignee !== "operator");
    const [toast, setToast] = useState<ToastMessage>();
    const [dragged, setDragged] = useState<MiraTask>();
    const board = useRef<HTMLDivElement>(null);
    const keyboardSource = useRef<Element | null>(null);
    const [arrival, setArrival] = useState<Pick<MiraTask, "id" | "status">>();
    // After a move the source card unmounts. Restore keyboard focus when
    // the destination query catches up, unless the user already moved on.
    const destination = arrival && columns[arrival.status].data;
    useLayoutEffect(() => {
        if (!arrival || !keyboardSource.current) return;
        const card =
            board.current?.querySelector<HTMLButtonElement>("button[data-arrived]");
        if (!card) return;
        // Let the destination layout settle before scrolling the focused card into view.
        const frame = requestAnimationFrame(() => {
            const active = document.activeElement;
            if (active === document.body || active === keyboardSource.current)
                card.focus();
            keyboardSource.current = null;
        });
        return () => cancelAnimationFrame(frame);
    }, [arrival, destination]);
    const move = useOperation((input: NonNullable<ReturnType<typeof taskMoveForDrop>>) =>
        api.mira.tasks.update.mutate(input)
    );
    return (
        <div className="@container/task-board flex min-w-0 flex-auto flex-col">
            {move.error && (
                <div className="mb-3">
                    <ErrorNotice error={move.error} />
                </div>
            )}
            <TaskProfiles value={profiles.data}>
                <MoveSurface
                    onStart={(item, keyboard) => {
                        if (!("task" in item)) return;
                        setToast(undefined);
                        setArrival(undefined);
                        keyboardSource.current = keyboard ? document.activeElement : null;
                        setDragged(item.task);
                    }}
                    onFinish={(item, target) => {
                        if (
                            typeof target === "string" &&
                            "task" in item &&
                            !move.isPending
                        ) {
                            const input = taskMoveForDrop(
                                item.task,
                                "task-column:" + target
                            );
                            if (input)
                                move.mutate(input, {
                                    onSuccess: ({ number }) => {
                                        setArrival({
                                            id: input.id,
                                            status: input.status,
                                        });
                                        if (input.status === "done") {
                                            setToast({
                                                id: number,
                                                tone: "positive",
                                                message: `Task #${number} moved to Done`,
                                                action: {
                                                    label: "Add comment",
                                                    icon: MessageSquarePlus,
                                                    onSelect: () => {
                                                        setToast(undefined);
                                                        onComment(number);
                                                    },
                                                },
                                            });
                                        }
                                    },
                                });
                        }
                        setDragged(undefined);
                    }}
                >
                    {/* Stacked lanes size the page. Side-by-side lanes scroll within the available height. */}
                    <div
                        ref={board}
                        className="grid min-w-0 flex-none grid-cols-1 gap-3 @min-[55rem]/task-board:min-h-40 @min-[55rem]/task-board:flex-1 @min-[55rem]/task-board:grid-cols-4 @min-[55rem]/task-board:grid-rows-[minmax(0,1fr)] @min-[55rem]/task-board:contain-[size]"
                        onAnimationEnd={(event) => {
                            if (event.animationName === "task-arrive")
                                setArrival(undefined);
                        }}
                    >
                        {miraTaskStates.map((status) => (
                            <TaskColumn
                                key={status}
                                status={status}
                                dragged={dragged}
                                arrivedId={
                                    arrival?.status === status ? arrival.id : undefined
                                }
                                moving={
                                    move.isPending && move.variables?.status === status
                                }
                                query={columns[status]}
                                filtered={Boolean(search) || assignee !== "all"}
                                onSelect={onSelect}
                                disabled={move.isPending}
                            />
                        ))}
                    </div>
                </MoveSurface>
            </TaskProfiles>
            <Toast toast={toast} onDismiss={() => setToast(undefined)} />
        </div>
    );
}
