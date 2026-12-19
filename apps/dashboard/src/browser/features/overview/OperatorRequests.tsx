import { Badge, Button, ErrorNotice, FeedRow, SectionPanel } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import {
    ChevronsDown,
    CirclePause,
    Inbox,
    MessageCircleQuestion,
    ShieldCheck,
} from "lucide-react";

import { RelatedLink } from "../../layout/RelatedLink";
import { MIRA } from "../mira/agentAppearance";
import { ATTENTION_PRIORITY } from "../mira/attention";
import { taskOwner } from "../mira/taskPresentation";
import type { OverviewReadings } from "./useOverviewReadings";

/** Surface questions, pending reviews and blocked work without taking decisions on the operator's behalf.
 * @param props - Conversation requests, drafts, blocked tasks and the shared failure state.
 * @returns Links to the responsible agent or task and the existing review UI for drafts.
 */
export function OperatorRequests({
    inbox,
    drafts,
    blocked,
    disconnected,
}: Pick<OverviewReadings, "inbox" | "drafts" | "blocked" | "disconnected">) {
    const tasks = new Map(
        blocked.data?.pages.flatMap((page) => page.rows).map((task) => [task.id, task])
    );
    const requests = inbox.data ?? [];
    const error = disconnected ? null : (inbox.error ?? blocked.error);
    const items = disconnected
        ? drafts.items.filter((item) => item.priority !== ATTENTION_PRIORITY.failed)
        : drafts.items;
    const visible =
        Boolean(error) || requests.length > 0 || tasks.size > 0 || items.length > 0;
    if (!visible) return drafts.dialog;

    return (
        <SectionPanel title="Needs your attention" icon={Inbox}>
            {error && <ErrorNotice error={error} />}
            <div className="relative grid min-w-0">
                <ul className="overview-feed divide-y divide-primary-700 overflow-y-auto">
                    {requests.map(
                        ({ conversationId, title, agent, question, request, count }) => {
                            const Icon = question ? MessageCircleQuestion : ShieldCheck;
                            return (
                                <li key={request}>
                                    <FeedRow
                                        render={(props) => (
                                            <Link
                                                {...props}
                                                to="/mira/$conversationId"
                                                params={{ conversationId }}
                                                search={{ request }}
                                            />
                                        )}
                                        icon={
                                            <Icon
                                                className={
                                                    question
                                                        ? "text-accent-300"
                                                        : "text-amber-300"
                                                }
                                            />
                                        }
                                        status={
                                            count > 1 && (
                                                <Badge
                                                    tone={question ? "info" : "warning"}
                                                >
                                                    {count} pending
                                                </Badge>
                                            )
                                        }
                                        detail={
                                            <span className="line-clamp-2 text-primary-300">
                                                {title}
                                            </span>
                                        }
                                    >
                                        <span>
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
                                        </span>
                                    </FeedRow>
                                </li>
                            );
                        }
                    )}
                    {items.map((item) => (
                        <li
                            key={item.id}
                            className="flex flex-wrap items-center gap-3 px-4 py-3 text-sm sm:px-5"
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
                    {[...tasks.values()].map((task) => (
                        <li key={task.id}>
                            <FeedRow
                                render={(props) => (
                                    <RelatedLink
                                        {...props}
                                        detail={{ kind: "task", id: task.number }}
                                    />
                                )}
                                icon={<CirclePause className="text-amber-300" />}
                                detail={
                                    <span className="line-clamp-2 text-primary-300">
                                        {task.title}
                                    </span>
                                }
                            >
                                <span>
                                    <strong>Blocked · #{task.number}</strong> ·{" "}
                                    {taskOwner(task)}
                                </span>
                            </FeedRow>
                        </li>
                    ))}
                    {blocked.hasNextPage && (
                        <li className="flex justify-center py-2">
                            <Button
                                size="sm"
                                variant="ghost"
                                icon={ChevronsDown}
                                busy={blocked.isFetchingNextPage}
                                disabled={blocked.isRefetching}
                                onClick={() => void blocked.fetchNextPage()}
                            >
                                {blocked.isFetchNextPageError
                                    ? "Try again"
                                    : "More blocked tasks"}
                            </Button>
                        </li>
                    )}
                </ul>
            </div>
            {drafts.dialog}
        </SectionPanel>
    );
}
