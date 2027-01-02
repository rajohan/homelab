import { toolLabel } from "@homelab/contracts/miraChatCommand";
import {
    ActionGroup,
    Badge,
    Button,
    buttonStyles,
    DetailFacts,
    DetailSection,
    EmptyState,
    ErrorNotice,
    EventTimeline,
    InfiniteScrollTrigger,
    Inspector,
    listContinuation,
    QueryStatus,
    Timestamp,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import {
    ChevronDown,
    History,
    MessageSquare,
    Play,
    ShieldCheck,
    Square,
    Wrench,
} from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MIRA, namedAgent } from "./agentAppearance";
import { AgentLabel } from "./AgentLabel";
import { AgentRunStatus } from "./AgentRunStatus";
import { DashboardCallLinks } from "./DashboardCallLinks";
import { unavailableReasons } from "./fallbackText";
import { modelName } from "./modelChoices";
import { PermissionSummary } from "./PermissionSummary";
import { RunPlan } from "./RunPlan";
import { toolOutcome } from "./statusTone";
import { useAgents } from "./useAgents";
import { useChatModels } from "./useChatModels";

/**
 * Inspect durable tool outcomes for the selected run, including old uncertain effects.
 * @returns A bounded history panel with paginated receipts and honest loading/error states.
 */
export function MiraRunDetails({
    id,
    onClose,
}: {
    readonly id: string;
    readonly onClose: () => void;
}) {
    const [inspectAccess, showAccess] = useState(false);
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "run", id],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.mira.runs.read.query(
                { id, ...(pageParam ? { before: pageParam } : {}) },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: 5000,
    });
    const run = query.data?.pages[0]?.run;
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    const calls = query.data?.pages.flatMap((page) => page.dashboard ?? []) ?? [];
    const stop = useOperation((runId: string, signal) =>
        api.mira.runs.cancel.mutate({ id: runId }, { signal })
    );
    const catalog = useChatModels();
    const profiles = useAgents(Boolean(run?.agent && run.agent !== MIRA.name));
    return (
        <Inspector
            compactTitle="Agent run"
            title={run?.title ?? "Run details"}
            icon={History}
            onClose={onClose}
            titleAccessory={run && <AgentRunStatus run={run} />}
        >
            <div className="space-y-4">
                {!query.isFetchNextPageError && (
                    <QueryStatus query={query} label="Loading run details…" />
                )}
                {run && (
                    <>
                        <DetailSection icon={Play} title="Execution">
                            <DetailFacts
                                layout="row"
                                items={[
                                    {
                                        label: "Agent",
                                        value: run.agent ? (
                                            <AgentLabel
                                                agent={namedAgent(
                                                    run.agent,
                                                    profiles.data
                                                )}
                                            >
                                                {run.agent}
                                            </AgentLabel>
                                        ) : (
                                            "Unknown"
                                        ),
                                    },
                                    {
                                        label: "Queued",
                                        value: <Timestamp value={run.createdAt} />,
                                    },
                                    {
                                        label: "Started",
                                        value: run.startedAt ? (
                                            <Timestamp value={run.startedAt} />
                                        ) : (
                                            "Not started"
                                        ),
                                    },
                                    {
                                        label: "Finished",
                                        value: run.finishedAt ? (
                                            <Timestamp value={run.finishedAt} />
                                        ) : (
                                            "Not finished"
                                        ),
                                    },
                                    ...(run.model
                                        ? [
                                              {
                                                  label: "Model",
                                                  value: modelName(
                                                      catalog.data?.models,
                                                      run.model
                                                  ),
                                              },
                                          ]
                                        : []),
                                ]}
                            />
                            {run.unavailable.length > 0 && (
                                <DetailFacts
                                    layout="inline"
                                    items={[
                                        {
                                            label: "Could not run it",
                                            value: run.unavailable
                                                .map(
                                                    (entry) =>
                                                        `${entry.name} (${unavailableReasons[entry.reason]})`
                                                )
                                                .join(", "),
                                        },
                                    ]}
                                />
                            )}
                            {run.message && (
                                <p className="rounded-lg border border-primary-700 bg-surface-card p-3 text-sm wrap-anywhere whitespace-pre-wrap text-primary-300">
                                    {run.message}
                                </p>
                            )}
                            {stop.error && stop.variables === run.id && (
                                <ErrorNotice error={stop.error} />
                            )}
                            <ActionGroup>
                                {(run.state === "queued" || run.state === "running") && (
                                    <Button
                                        variant="stop"
                                        icon={Square}
                                        disabled={
                                            query.isRefetchError ||
                                            run.cancelRequested ||
                                            stop.isPending
                                        }
                                        busy={stop.isPending}
                                        busyLabel="Stopping…"
                                        onClick={() => stop.mutate(run.id)}
                                    >
                                        {run.cancelRequested ? "Stopping…" : "Stop"}
                                    </Button>
                                )}
                                {run.conversationAvailable && (
                                    <Link
                                        to="/mira/$conversationId"
                                        params={{ conversationId: run.conversationId }}
                                        className={buttonStyles()}
                                    >
                                        <MessageSquare size={16} aria-hidden="true" />{" "}
                                        Open chat
                                    </Link>
                                )}
                            </ActionGroup>
                        </DetailSection>
                        {run.state === "running" && !run.cancelRequested && (
                            <details
                                onToggle={(event) => showAccess(event.currentTarget.open)}
                                className="group/permissions rounded-xl border border-primary-700 bg-surface-card"
                            >
                                <summary className="flex min-h-12 cursor-pointer list-none items-center gap-2 rounded-xl p-3 font-medium text-primary-100 hover:bg-primary-800">
                                    <ShieldCheck size={17} aria-hidden="true" />
                                    Agent access
                                    <ChevronDown
                                        size={16}
                                        className="ml-auto group-open/permissions:rotate-180"
                                        aria-hidden="true"
                                    />
                                </summary>
                                {inspectAccess && (
                                    <div className="p-3 pt-1">
                                        <PermissionSummary
                                            selection={{ runId: run.id }}
                                        />
                                    </div>
                                )}
                            </details>
                        )}
                        <RunPlan
                            steps={run.activity?.plan}
                            change={run.activity?.planChange}
                            since={
                                query.isRefetchError
                                    ? undefined
                                    : run.activity?.stepStartedAt
                            }
                            live={run.state === "running" && !run.cancelRequested}
                        />
                        <DetailSection icon={Wrench} title="Tool outcomes">
                            {rows.length > 0 ? (
                                <EventTimeline
                                    presentation="feed"
                                    events={rows.map((tool) => {
                                        const { label, tone } = toolOutcome(tool);
                                        const requests = calls.filter(
                                            (call) => call.receipt === tool.id
                                        );
                                        return {
                                            id: tool.id,
                                            time: new Date(tool.createdAt).toISOString(),
                                            title: toolLabel(tool.tool),
                                            tone,
                                            badge: <Badge tone={tone}>{label}</Badge>,
                                            detail:
                                                requests.length > 0 ? (
                                                    <DashboardCallLinks
                                                        calls={requests}
                                                        tool={tool.tool}
                                                        message={tool.message}
                                                    />
                                                ) : (
                                                    tool.message
                                                ),
                                        };
                                    })}
                                />
                            ) : (
                                <EmptyState message="No tool calls recorded for this run." />
                            )}
                            <InfiniteScrollTrigger
                                itemCount={rows.length}
                                {...listContinuation(
                                    query,
                                    "Loading older tool outcomes…",
                                    "next"
                                )}
                            />
                        </DetailSection>
                    </>
                )}
            </div>
        </Inspector>
    );
}
