import { Button, ErrorNotice, queryRefresh, SectionPanel } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import {
    ChevronRight,
    CirclePause,
    Inbox,
    MessageCircleQuestion,
    ShieldCheck,
} from "lucide-react";

import { MIRA } from "../mira/agentAppearance";
import { operatorInbox } from "../mira/operatorInbox";
import { taskOwner } from "../mira/taskPresentation";
import { useRequestAttention } from "../mira/useRequestAttention";
import { useTaskColumn } from "../mira/useTaskColumn";

const refresh = queryRefresh("normal");
const row =
    "flex min-h-12 min-w-0 items-center gap-3 rounded-lg p-3 text-sm hover:bg-primary-800 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300";

/** Surface questions, pending reviews and blocked work without taking decisions on the operator's behalf.
 * @returns Links to the responsible agent or task and the existing review UI for drafts.
 */
export function OperatorRequests() {
    const inbox = useQuery(operatorInbox);
    const drafts = useRequestAttention(undefined, refresh.refetchInterval);
    const blocked = useTaskColumn("blocked", "", "all");
    const tasks = blocked.data?.pages.flatMap((page) => page.rows) ?? [];
    const requests = inbox.data ?? [];
    const error = inbox.error ?? blocked.error;
    if (
        !error &&
        requests.length === 0 &&
        tasks.length === 0 &&
        drafts.items.length === 0
    )
        return drafts.dialog;

    return (
        <SectionPanel title="Needs your attention" icon={Inbox}>
            {error && <ErrorNotice error={error} />}
            <ul className="max-h-[min(15rem,40dvh)] divide-y divide-primary-700 overflow-y-auto">
                {requests.map(({ conversationId, title, agent, question }) => {
                    const Icon = question ? MessageCircleQuestion : ShieldCheck;
                    return (
                        <li key={JSON.stringify([conversationId, agent, question])}>
                            <Link
                                className={row}
                                to="/mira/$conversationId"
                                params={{ conversationId }}
                            >
                                <Icon
                                    size={18}
                                    aria-hidden="true"
                                    className="shrink-0 text-accent-300"
                                />
                                <span className="min-w-0 flex-1 wrap-anywhere">
                                    {question || agent ? (
                                        <>
                                            <strong>{agent ?? MIRA.name}</strong>{" "}
                                            {question
                                                ? "needs your input"
                                                : "has a request to review"}
                                        </>
                                    ) : (
                                        <strong>Review requested</strong>
                                    )}
                                    <span className="block truncate text-primary-300">
                                        {title}
                                    </span>
                                </span>
                                <ChevronRight
                                    size={18}
                                    aria-hidden="true"
                                    className="shrink-0"
                                />
                            </Link>
                        </li>
                    );
                })}
                {drafts.items.map((item) => (
                    <li
                        key={item.id}
                        className="flex flex-wrap items-center gap-3 p-2 text-sm"
                    >
                        {item.picture}
                        <span className="min-w-0 flex-1 basis-40 wrap-anywhere">
                            {item.title} · {item.line}
                        </span>
                        {item.actions.map((action) => (
                            <Button
                                key={action.label}
                                icon={action.icon}
                                variant="secondary"
                                busy={Boolean(action.busy)}
                                busyLabel={action.busyLabel ?? "Please wait…"}
                                disabled={Boolean(action.disabled)}
                                onClick={action.onClick}
                            >
                                {action.label}
                            </Button>
                        ))}
                    </li>
                ))}
                {tasks.slice(0, 3).map((task) => (
                    <li key={task.id}>
                        <Link className={row} to="/tasks" search={{ task: task.number }}>
                            <CirclePause
                                size={18}
                                aria-hidden="true"
                                className="shrink-0 text-amber-300"
                            />
                            <span className="min-w-0 flex-1 wrap-anywhere">
                                <strong>Blocked · #{task.number}</strong> ·{" "}
                                {taskOwner(task)}
                                <span className="block truncate text-primary-300">
                                    {task.title}
                                </span>
                            </span>
                            <ChevronRight
                                size={18}
                                aria-hidden="true"
                                className="shrink-0"
                            />
                        </Link>
                    </li>
                ))}
            </ul>
            {(tasks.length > 3 || blocked.hasNextPage) && (
                <Link
                    className="inline-flex min-h-11 items-center px-2 text-sm text-accent-300 underline"
                    to="/tasks"
                >
                    Open task board
                </Link>
            )}
            {drafts.dialog}
        </SectionPanel>
    );
}
