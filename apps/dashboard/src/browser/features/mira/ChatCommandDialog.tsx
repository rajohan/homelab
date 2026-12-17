import type { MiraTask } from "@homelab/contracts/mira";
import { ErrorNotice, LoadingState, Modal } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { CircleHelp, Target } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import type { ChatCommand } from "./chatCommands";
import { TaskDetail } from "./TaskDetail";
import { TaskEditor } from "./TaskEditor";

/** Show command help or the linked task using the same controls as the board.
 * @returns The current command's dialog, including unavailable task feedback.
 */
export function ChatCommandDialog({
    mode,
    commands,
    taskId,
    onClose,
}: {
    readonly mode: "help" | "goal";
    readonly commands: readonly ChatCommand[];
    readonly taskId: string | undefined;
    readonly onClose: () => void;
}) {
    const [editing, setEditing] = useState<MiraTask>();
    const task = useQuery({
        queryKey: ["operations", "mira", "task", taskId, "detail"],
        queryFn: ({ signal }) => api.mira.tasks.read.query({ id: taskId! }, { signal }),
        enabled: mode === "goal" && !!taskId,
    });
    if (mode === "help")
        return (
            <Modal title="Chat commands" icon={CircleHelp} onClose={onClose}>
                <dl className="grid grid-cols-[auto_minmax(0,1fr)] items-center gap-3 text-sm">
                    {commands.map(({ key, label, icon: Icon }) => (
                        <div key={key} className="contents">
                            <dt className="flex items-center gap-2 text-accent-200">
                                <Icon size={16} aria-hidden />
                                <code>{key}</code>
                            </dt>
                            <dd>{label}</dd>
                        </div>
                    ))}
                </dl>
            </Modal>
        );
    if (editing) return <TaskEditor task={editing} onClose={onClose} />;
    if (taskId && task.data)
        return <TaskDetail task={task.data} onEdit={setEditing} onClose={onClose} />;
    return (
        <Modal title="Chat goal" icon={Target} onClose={onClose}>
            {taskId ? (
                task.error ? (
                    <ErrorNotice error={task.error} />
                ) : (
                    <LoadingState label="Loading linked task…" />
                )
            ) : (
                <div className="grid gap-3 text-sm">
                    <p>
                        Type <code>/goal</code> followed by what you want to achieve.
                    </p>
                    <p className="rounded-lg bg-surface-panel p-3 font-mono wrap-anywhere">
                        /goal Check tonight’s backups and report any missing hosts.
                    </p>
                    <p>
                        This starts one linked task. Use /goal again to check progress.
                        Completing the task archives this chat.
                    </p>
                </div>
            )}
        </Modal>
    );
}
