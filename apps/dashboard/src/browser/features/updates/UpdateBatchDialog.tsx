import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Badge,
    Checkbox,
    ConfirmDialog,
    DetailEntry,
    DetailFacts,
    DetailList,
    ErrorNotice,
    LoadingState,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { PackageCheck } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { nonEmpty } from "../../api/nonEmpty";
import { useJobOperation } from "../jobs/useJobOperation";
import { prepareUpdate } from "./prepareUpdate";
import { updateVersion } from "./updateVersion";

type Entry = ToolContracts["ops_updates_batchPlan"]["unpagedOutput"]["entries"][number];

function entryKey(entry: Entry) {
    return JSON.stringify([entry.source, entry.item.id]);
}

/**
 * Review every included and excluded update before submitting a revision-fenced host batch.
 * @param props - Explicit source scope or all hosts, plus the caller's close callback.
 * @returns A selectable confirmation that cannot submit a pending or failed plan.
 */
export function UpdateBatchDialog({
    source,
    label,
    onClose,
}: {
    readonly source?: string;
    readonly label?: string;
    readonly onClose: () => void;
}) {
    const [requestId] = useState(() => crypto.randomUUID());
    const [excluded, setExcluded] = useState<ReadonlySet<string>>(() => new Set());
    const query = useQuery({
        queryKey: ["operations", "updates", "batch", source ?? null, requestId],
        queryFn: async ({ signal }) => {
            await prepareUpdate({ requestId, ...(source ? { source } : {}) }, signal);
            return api.updates.batchPlan.query(source ? { source } : {}, { signal });
        },
        // Each dialog reviews one snapshot. Submission checks its revision again.
        staleTime: "static",
        gcTime: 0,
        retry: false,
    });
    const operation = useJobOperation(
        (input: ToolContracts["ops_updates_batchRequest"]["input"], signal) =>
            api.updates.batchRequest.mutate(input, { signal })
    );
    const plan = query.data;
    const isIncluded = (entry: Entry) =>
        entry.reason === null && !excluded.has(entryKey(entry));
    const included = plan?.entries.filter(isIncluded) ?? [];
    const hostCount = new Set(included.map((entry) => entry.source)).size;
    const disabled = query.isFetching || query.isError || !plan || included.length === 0;
    return (
        <ConfirmDialog
            title={
                label
                    ? `Review all updates on ${label}`
                    : "Review updates across all hosts"
            }
            description="Updates run in sequence on each host. If an update fails, the remaining updates on that host stop. Hosts will not restart automatically."
            confirmLabel={
                included.length > 0
                    ? `Install ${included.length} ${included.length === 1 ? "update" : "updates"}`
                    : "Install updates"
            }
            confirmDisabled={disabled}
            variant="primary"
            size="wide"
            onClose={onClose}
            onConfirm={async () => {
                if (disabled || !plan) throw new Error("The update plan is not ready.");
                await operation.mutateAsync({
                    ...(source ? { source } : {}),
                    revision: plan.revision,
                    requestId,
                    items: nonEmpty(
                        included.map((entry) => ({
                            source: entry.source,
                            item: entry.item.id,
                        }))
                    ),
                });
                onClose();
            }}
        >
            {query.isFetching && (
                <LoadingState label="Reading current package versions and preparing the update plan…" />
            )}
            {query.isError && <ErrorNotice error={query.error} />}
            {plan && !query.isError && (
                <div className="space-y-4">
                    {plan.entries.length > 0 && (
                        <output
                            aria-label="Update selection"
                            className="flex flex-wrap items-center gap-2"
                        >
                            {plan.eligible > 0 && (
                                <Badge tone={included.length > 0 ? "info" : "neutral"}>
                                    {included.length} of {plan.eligible} selected
                                    {hostCount > 0 &&
                                        ` · ${hostCount} ${hostCount === 1 ? "host" : "hosts"}`}
                                </Badge>
                            )}
                            {plan.excluded > 0 && (
                                <Badge tone="warning">
                                    {plan.excluded}{" "}
                                    {plan.excluded === 1 ? "update" : "updates"} excluded
                                </Badge>
                            )}
                        </output>
                    )}
                    <DetailList
                        icon={PackageCheck}
                        title="Update plan"
                        defaultField="Host"
                        rows={plan.entries}
                        getKey={entryKey}
                        sorts={[
                            { label: "Software", value: (row) => row.item.name },
                            { label: "Host", value: (row) => row.sourceLabel },
                            { label: "Installed", value: (row) => row.item.installed },
                            { label: "Available", value: (row) => row.item.available },
                            {
                                label: "Status",
                                value: isIncluded,
                            },
                        ]}
                        empty="No updates are available."
                        render={(entry) => {
                            const key = entryKey(entry);
                            const selected = isIncluded(entry);
                            return (
                                <div className="flex items-start gap-3">
                                    <span className="mt-0.5 grid min-h-6 place-items-center">
                                        <Checkbox
                                            label={`Include ${entry.item.name} on ${entry.sourceLabel}`}
                                            checked={selected}
                                            disabled={
                                                entry.reason !== null ||
                                                operation.isPending
                                            }
                                            onChange={(checked) =>
                                                setExcluded((current) => {
                                                    const next = new Set(current);
                                                    if (checked) next.delete(key);
                                                    else next.add(key);
                                                    return next;
                                                })
                                            }
                                        />
                                    </span>
                                    <div className="min-w-0 flex-1">
                                        <DetailEntry
                                            name={entry.item.name}
                                            description={entry.sourceLabel}
                                            accessory={
                                                <Badge
                                                    tone={
                                                        selected ? "positive" : "neutral"
                                                    }
                                                >
                                                    {selected
                                                        ? "Included"
                                                        : "Not included"}
                                                </Badge>
                                            }
                                        >
                                            <DetailFacts
                                                items={[
                                                    {
                                                        label: "Installed",
                                                        value: updateVersion(
                                                            entry.item,
                                                            "installed"
                                                        ),
                                                    },
                                                    {
                                                        label: "Available",
                                                        value: updateVersion(
                                                            entry.item,
                                                            "available"
                                                        ),
                                                    },
                                                ]}
                                            />
                                        </DetailEntry>
                                        {entry.reason && (
                                            <p className="mt-1 text-xs text-primary-400">
                                                {entry.reason}
                                            </p>
                                        )}
                                    </div>
                                </div>
                            );
                        }}
                    />
                </div>
            )}
        </ConfirmDialog>
    );
}
