import { toolLabel } from "@homelab/contracts/miraChatCommand";
import {
    Badge,
    DetailFacts,
    DetailSection,
    ErrorNotice,
    EventTimeline,
    formatDateTime,
    InfiniteScrollTrigger,
    LoadingState,
    Modal,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { History, Play, Wrench } from "lucide-react";

import { api } from "../../api/client";
import { miraStatusTone } from "./statusTone";
import { useChatModels } from "./useChatModels";

/** Why a model could not run a run's work, as its details say it. */
const unavailableReasons = {
    disconnected: "account not connected",
    signedOut: "signed out",
    limited: "allowance spent or rate-limited",
    notOffered: "model not offered",
    failed: "provider failed to start",
} as const;

/**
 * Inspect durable tool outcomes for the selected run, including old uncertain effects.
 * @returns A bounded historical dialog with paginated receipts and honest loading/error states.
 */
export function MiraRunDetails({
    id,
    onClose,
}: {
    readonly id: string;
    readonly onClose: () => void;
}) {
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "run", id],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam }) =>
            api.mira.runs.read.query({ id, ...(pageParam ? { before: pageParam } : {}) }),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: 5000,
    });
    const run = query.data?.pages[0]?.run;
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    const catalog = useChatModels();
    const model = catalog.data?.models.find((entry) => entry.model === run?.model);
    return (
        <Modal
            title={run?.title ?? "Run details"}
            icon={History}
            size="detail"
            keepTitleAccessoryInline
            onClose={onClose}
            titleAccessory={
                run && (
                    <Badge tone={miraStatusTone(run.state)}>
                        {run.state.replaceAll("_", " ")}
                    </Badge>
                )
            }
        >
            <div className="space-y-4">
                {query.isPending && <LoadingState label="Loading run details…" />}
                {query.error && <ErrorNotice error={query.error} />}
                {run && (
                    <>
                        <DetailSection icon={Play} title="Execution">
                            <DetailFacts
                                items={[
                                    {
                                        label: "Queued",
                                        value: formatDateTime(run.createdAt),
                                    },
                                    {
                                        label: "Started",
                                        value: run.startedAt
                                            ? formatDateTime(run.startedAt)
                                            : "Not started",
                                    },
                                    {
                                        label: "Finished",
                                        value: run.finishedAt
                                            ? formatDateTime(run.finishedAt)
                                            : "Not finished",
                                    },
                                    ...(run.model
                                        ? [
                                              {
                                                  label: "Model",
                                                  value: model?.displayName || run.model,
                                              },
                                          ]
                                        : []),
                                    ...(run.unavailable.length > 0
                                        ? [
                                              {
                                                  label: "Could not run it",
                                                  value: run.unavailable
                                                      .map(
                                                          (entry) =>
                                                              `${entry.name} (${unavailableReasons[entry.reason]})`
                                                      )
                                                      .join(", "),
                                              },
                                          ]
                                        : []),
                                ]}
                            />
                            {run.message && (
                                <p className="text-sm wrap-anywhere text-primary-300">
                                    {run.message}
                                </p>
                            )}
                        </DetailSection>
                        <DetailSection icon={Wrench} title="Tool outcomes">
                            {rows.length > 0 ? (
                                <EventTimeline
                                    presentation="feed"
                                    events={rows.map((tool) => {
                                        const tone = miraStatusTone(tool.state);
                                        return {
                                            id: tool.id,
                                            time: new Date(tool.createdAt).toISOString(),
                                            title: toolLabel(tool.tool),
                                            tone: tone === "info" ? "neutral" : tone,
                                            badge: (
                                                <Badge tone={tone}>
                                                    {tool.state === "unknown"
                                                        ? "Outcome unknown"
                                                        : tool.state.replaceAll("_", " ")}
                                                </Badge>
                                            ),
                                            detail: tool.message,
                                        };
                                    })}
                                />
                            ) : (
                                <p className="text-sm text-primary-400">
                                    No tool calls recorded for this run.
                                </p>
                            )}
                            <InfiniteScrollTrigger
                                itemCount={rows.length}
                                hasMore={query.hasNextPage}
                                loading={query.isFetchingNextPage}
                                refreshing={query.isRefetching}
                                error={query.isError ? query.error : undefined}
                                loadingLabel="Loading older tool outcomes…"
                                onLoadMore={() =>
                                    void (query.isRefetchError
                                        ? query.refetch()
                                        : query.fetchNextPage())
                                }
                            />
                        </DetailSection>
                    </>
                )}
            </div>
        </Modal>
    );
}
