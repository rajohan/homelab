import type { MiraTask } from "@homelab/contracts/mira";
import { markdownPreview } from "@homelab/markdown/preview";
import { Badge, formatDateTime, Timestamp } from "@homelab/ui";
import { CalendarCheck, CalendarDays, GripVertical, History } from "lucide-react";
import { useContext } from "react";

import { namedAgent } from "./agentAppearance";
import { AgentLabel } from "./AgentLabel";
import { taskOwner, taskPriorityTone, TaskProfiles } from "./taskPresentation";

const taskDate = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });

/**
 * Present task metadata consistently in the board and its drag preview.
 * @returns A compact card body with priority, labels, assignment and dates.
 */
export function TaskCardContent({ task }: { readonly task: MiraTask }) {
    const preview = markdownPreview(task.description);
    const profiles = useContext(TaskProfiles);
    const owner = taskOwner(task);
    const completed = task.status === "done" && task.completedAt;
    const timestamp = completed || task.updatedAt;
    const DateIcon = completed ? CalendarCheck : History;
    return (
        <div className="space-y-2.5 p-3.5">
            <div className="flex items-start justify-between gap-2">
                <p className="line-clamp-3 min-w-0 text-sm font-semibold wrap-anywhere text-primary-50">
                    <span className="me-1.5 font-normal text-primary-400 tabular-nums">
                        #{task.number}
                    </span>
                    {task.title}
                </p>
                <GripVertical
                    aria-hidden="true"
                    size={20}
                    className="pointer-events-none shrink-0 text-primary-400"
                />
            </div>
            {preview && (
                <p className="line-clamp-2 text-xs leading-5 wrap-anywhere text-primary-400">
                    {preview}
                </p>
            )}
            <div className="flex flex-wrap items-center gap-1.5">
                <Badge tone={taskPriorityTone(task.priority)}>{task.priority}</Badge>
                {task.autoStart && <Badge tone="info">Auto start</Badge>}
                {task.labels.slice(0, 3).map((label, index) => (
                    <Badge key={index + ":" + label}>{label}</Badge>
                ))}
                {task.labels.length > 3 && (
                    <span className="text-xs text-primary-400">
                        +{task.labels.length - 3}
                    </span>
                )}
            </div>
            <div className="space-y-2 border-t border-primary-700/60 pt-2.5 text-xs text-primary-400">
                {task.dueAt && (
                    <div className="flex items-center gap-1.5 text-primary-300">
                        <CalendarDays size={14} aria-hidden="true" className="shrink-0" />
                        Due <Timestamp value={task.dueAt} />
                    </div>
                )}
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <AgentLabel
                        agent={
                            task.assignee === "operator"
                                ? "operator"
                                : namedAgent(owner, profiles)
                        }
                    >
                        {owner}
                    </AgentLabel>
                    <time
                        className="ms-auto inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap tabular-nums"
                        dateTime={timestamp}
                        title={`${completed ? "Completed" : "Updated"} ${formatDateTime(timestamp)}`}
                    >
                        <DateIcon size={14} aria-hidden="true" />
                        {taskDate.format(new Date(timestamp))}
                    </time>
                </div>
            </div>
        </div>
    );
}
