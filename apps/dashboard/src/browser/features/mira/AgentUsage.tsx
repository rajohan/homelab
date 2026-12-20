import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    ChoiceBar,
    DetailSection,
    EmptyState,
    formatMetric,
    Inspector,
    queryRefresh,
    QueryStatus,
    TimeSeriesChart,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ChartNoAxesCombined, Clock, Gauge, Layers, Users } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { ProviderQuota } from "./ProviderQuota";
import { UsageBreakdown } from "./UsageBreakdown";
import { useWorkChoices } from "./useWorkChoices";

type Period = ToolContracts["mira_runs_usage"]["input"]["period"];
type Measure = "runs" | "tokens" | "seconds";
const periods = [
    { value: "7d", label: "7 days" },
    { value: "30d", label: "30 days" },
    { value: "90d", label: "90 days" },
] as const;
const measures = [
    { value: "runs", label: "Runs" },
    { value: "tokens", label: "Tokens" },
    { value: "seconds", label: "Time" },
] as const;

/** Compare the current account limits with the operator's retained run measurements.
 * @param props - The originating list and the action that returns to it.
 * @returns Usage grouped by the final model and agent, with explicit measurement coverage.
 */
export function AgentUsage({
    returnTo,
    onClose,
}: {
    readonly returnTo: string;
    readonly onClose: () => void;
}) {
    const [period, setPeriod] = useState<Period>("7d");
    const [metric, setMetric] = useState<Measure>("tokens");
    const [group, setGroup] = useState<"agents" | "models">("agents");
    const choices = useWorkChoices();
    const { catalog, fresh } = choices;
    const quotas = catalog.data?.quotas ?? [];
    const query = useQuery({
        queryKey: ["operations", "mira", "usage", period],
        queryFn: ({ signal }) => api.mira.runs.usage.query({ period }, { signal }),
        ...queryRefresh("slow"),
        retry: false,
    });
    const history = query.isError ? undefined : query.data;
    const summary = history?.totals;
    const total = summary?.runs ?? 0;
    const label = {
        seconds: "Finished run time",
        tokens: "Reported tokens",
        runs: "Runs started",
    }[metric];
    const runs = total === 1 ? "1 run" : formatMetric(total) + " runs";
    const description = {
        tokens: `Tokens reported for ${summary?.reported} of ${runs}. Counts include cached input once and cover the final model only.`,
        seconds: `Duration recorded for ${summary?.finished} of ${runs}. Overlapping runs count separately.`,
        runs: "Includes manual, delegated and automated work.",
    }[metric];
    const available =
        !!summary &&
        summary[metric] !== null &&
        (metric !== "seconds" || summary.finished > 0);
    const measure = metric === "seconds" ? "seconds" : "number";
    const since = history ? Date.parse(history.since) : 0;
    const series =
        history?.days.map((day, index) => {
            let value = day[metric];
            if (day.runs === 0) value = 0;
            else if (metric === "seconds" && day.finished === 0) value = null;
            return { time: since + (index + 1) * 86_400_000, value };
        }) ?? [];
    return (
        <Inspector
            title="Agent usage"
            icon={ChartNoAxesCombined}
            returnTo={returnTo}
            onClose={onClose}
        >
            <div className="space-y-4">
                <ChoiceBar<Period>
                    size="field"
                    label="Usage period"
                    fullWidth
                    options={periods}
                    value={period}
                    onChange={setPeriod}
                />
                <QueryStatus query={query} label="Reading usage…" source="Agent usage" />
                {history &&
                    summary &&
                    (total === 0 ? (
                        <EmptyState
                            icon={Clock}
                            message="No runs started in this period."
                        />
                    ) : (
                        <DetailSection icon={ChartNoAxesCombined} title="History">
                            <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-2">
                                <strong className="text-xl font-semibold text-primary-50 tabular-nums">
                                    {available
                                        ? formatMetric(summary[metric], measure)
                                        : runs}
                                </strong>
                                <span className="text-xs text-primary-300">
                                    {available ? label : "Runs started"}
                                </span>
                            </div>
                            <ChoiceBar<Measure>
                                size="field"
                                label="Daily measure"
                                fullWidth
                                options={measures}
                                value={metric}
                                onChange={setMetric}
                            />
                            {available ? (
                                <TimeSeriesChart
                                    compact
                                    label={label + " per 24 hours"}
                                    unit={measure}
                                    series={[{ key: metric, label, points: series }]}
                                />
                            ) : (
                                <EmptyState
                                    message={
                                        metric === "tokens"
                                            ? "No token counts reported."
                                            : "No finished runs with recorded times."
                                    }
                                />
                            )}
                            <p className="text-xs leading-relaxed text-primary-400">
                                {description} Grouped by start time in 24-hour intervals.
                            </p>
                        </DetailSection>
                    ))}
                <DetailSection icon={Gauge} title="Current quotas">
                    <QueryStatus
                        query={catalog}
                        label="Checking quotas…"
                        source="Provider quotas"
                    />
                    {catalog.isSuccess &&
                        (quotas.length === 0 ? (
                            <EmptyState message="No quotas reported." />
                        ) : (
                            <div className="divide-y divide-primary-700">
                                {quotas.map((quota) => (
                                    <div
                                        key={quota.provider}
                                        className="flex flex-wrap items-center justify-between gap-x-2 text-sm wrap-anywhere"
                                    >
                                        <span className="min-w-0 font-medium">
                                            {quota.name}
                                        </span>
                                        <ProviderQuota
                                            quotas={quotas}
                                            provider={quota.provider}
                                            fresh={fresh}
                                            showSummary
                                        />
                                    </div>
                                ))}
                            </div>
                        ))}
                </DetailSection>
                {history && total > 0 && (
                    <DetailSection
                        icon={group === "agents" ? Users : Layers}
                        title="Breakdown"
                    >
                        <ChoiceBar<"agents" | "models">
                            size="field"
                            label="Group runs by"
                            fullWidth
                            value={group}
                            onChange={setGroup}
                            options={[
                                { value: "agents", label: "Agents" },
                                { value: "models", label: "Models" },
                            ]}
                        />
                        <UsageBreakdown
                            choices={choices}
                            history={history}
                            group={group}
                            metric={metric}
                        />
                    </DetailSection>
                )}
            </div>
        </Inspector>
    );
}
