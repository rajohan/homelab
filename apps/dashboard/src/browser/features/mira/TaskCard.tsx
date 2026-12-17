import type { MiraTask } from "@homelab/contracts/mira";
import { useContext } from "react";

import { MoveContext } from "./moveGesture";
import { TaskCardContent } from "./TaskCardContent";

/**
 * Open a task on click or Enter and move it by dragging or pressing Space.
 * @returns A full-card drag surface with native button activation.
 */
export function TaskCard({
    task,
    arrived,
    disabled,
    onSelect,
}: {
    readonly task: MiraTask;
    readonly arrived: boolean;
    readonly disabled: boolean;
    readonly onSelect: (task: MiraTask) => void;
}) {
    const surface = useContext(MoveContext);
    return (
        <button
            onPointerDown={(event) => {
                if (!disabled) surface?.start(event, { task });
            }}
            onKeyDown={(event) => {
                if (!disabled) surface?.start(event, { task });
            }}
            aria-keyshortcuts="Space"
            id={`task-${task.number}`}
            type="button"
            aria-label={`Open task #${task.number}: ${task.title}`}
            title="Enter to open. Space and arrow keys to move."
            onClick={(event) => {
                if (!event.defaultPrevented) onSelect(task);
            }}
            data-dragging={surface?.active?.id === "task-" + task.number || undefined}
            data-arrived={arrived || undefined}
            className="motion-safe:data-arrived:animate-task-arrive block w-full shrink-0 cursor-grab rounded-xl border border-primary-700 bg-surface-card text-left shadow-sm shadow-black/25 transition-colors duration-150 select-none hover:border-primary-500 focus-visible:outline-2 focus-visible:outline-accent-400 active:cursor-grabbing data-drag-preview:border-accent-400 data-dragging:border-dashed data-dragging:border-primary-500 data-dragging:bg-transparent data-dragging:shadow-none data-inspected:border-accent-400 data-inspected:ring-1 data-inspected:ring-accent-400/40 motion-safe:data-drag-preview:rotate-1 motion-reduce:transition-none data-dragging:[&>div]:opacity-35"
        >
            <TaskCardContent task={task} />
        </button>
    );
}
