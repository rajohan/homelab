import {
    DragDropProvider,
    DragOverlay,
    KeyboardSensor,
    PointerSensor,
} from "@dnd-kit/react";
import { type MiraTask, miraTaskStates } from "@homelab/contracts/mira";
import { ErrorNotice, Toast, type ToastMessage } from "@homelab/ui";
import { MessageSquarePlus } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { TaskCardContent } from "./TaskCardContent";
import { TaskColumn } from "./TaskColumn";
import { taskMoveForDrop } from "./taskPresentation";
import type { useTaskColumn } from "./useTaskColumn";

const sensors = [
    PointerSensor,
    KeyboardSensor.configure({
        offset: 40,
        preventActivation: (event, source) =>
            event.key === "Enter" || event.target !== source.element,
    }),
];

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
        // The drag sensor restores focus to the source on its next frame.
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
        <div className="@container/task-board flex min-h-40 min-w-0 flex-1 flex-col gap-3">
            {move.error && <ErrorNotice error={move.error} />}
            <DragDropProvider
                sensors={sensors}
                onDragStart={({ operation }) => {
                    setToast(undefined);
                    setArrival(undefined);
                    keyboardSource.current =
                        operation.activatorEvent instanceof KeyboardEvent
                            ? document.activeElement
                            : null;
                    const id = operation.source?.id;
                    const task = Object.values(columns)
                        .flatMap((column) => column.data?.pages ?? [])
                        .flatMap((page) => page.rows)
                        .find((row) => `task:${row.id}` === id);
                    setDragged(task);
                }}
                onDragEnd={({ canceled, operation }) => {
                    if (!canceled && !move.isPending) {
                        const input = taskMoveForDrop(dragged, operation.target?.id);
                        if (input)
                            move.mutate(input, {
                                onSuccess: ({ number }) => {
                                    setArrival({ id: input.id, status: input.status });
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
                <div
                    ref={board}
                    className="grid min-w-0 flex-none grid-cols-1 gap-3 p-px @min-[55rem]/task-board:min-h-0 @min-[55rem]/task-board:flex-1 @min-[55rem]/task-board:grid-cols-4 @min-[55rem]/task-board:grid-rows-[minmax(0,1fr)]"
                    onAnimationEnd={(event) => {
                        if (event.animationName === "task-arrive") setArrival(undefined);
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
                            moving={move.isPending && move.variables?.status === status}
                            query={columns[status]}
                            filtered={Boolean(search) || assignee !== "all"}
                            onSelect={onSelect}
                            disabled={move.isPending}
                        />
                    ))}
                </div>
                <DragOverlay dropAnimation={null}>
                    {dragged && (
                        <div
                            aria-hidden="true"
                            className="relative w-full cursor-grabbing rounded-lg border border-accent-400 bg-primary-800 shadow-xl shadow-black/45 motion-safe:rotate-1"
                        >
                            <TaskCardContent task={dragged} />
                        </div>
                    )}
                </DragOverlay>
            </DragDropProvider>
            <Toast toast={toast} onDismiss={() => setToast(undefined)} />
        </div>
    );
}
