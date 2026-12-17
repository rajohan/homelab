import { type HistoryRange, historyRanges } from "@homelab/contracts/infrastructure";
import {
    DetailSection,
    ErrorNotice,
    LoadingState,
    queryRefresh,
    TimeRangeSelect,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ChartNoAxesCombined } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { AskMira } from "../operator/AskMira";
import { ResourceHistoryCharts } from "./ResourceHistoryCharts";
import { useMetricsConfigured } from "./useInfrastructure";

/**
 * Load bounded resource history only while the application's details are open.
 * @returns Range selection and periodically refreshed application charts.
 */
export function ApplicationHistory({
    id,
    anchor,
    host,
    name,
}: {
    readonly anchor: string;
    readonly id: string;
    readonly name: string;
    readonly host: string;
}) {
    const [range, setRange] = useState<HistoryRange>("6h");
    const configured = useMetricsConfigured();
    const query = useQuery({
        enabled: configured,
        queryKey: ["operations", "infrastructure", "applicationHistory", id, range],
        queryFn: ({ signal }) =>
            api.infrastructure.applicationHistory.query({ id, range }, { signal }),
        staleTime: 60_000,
        ...queryRefresh("history"),
        retry: false,
    });
    if (!configured)
        return (
            <DetailSection
                anchor={anchor}
                title="Resource history"
                icon={ChartNoAxesCombined}
            >
                <p className="text-sm text-primary-400">
                    Metrics history is not configured.
                </p>
            </DetailSection>
        );
    return (
        <DetailSection
            anchor={anchor}
            icon={ChartNoAxesCombined}
            title="Resource history"
            actions={
                <div className="flex min-w-0 items-center gap-1">
                    <AskMira
                        subject={{ kind: "resource history", name, id, host, range }}
                    />
                    <TimeRangeSelect
                        ranges={historyRanges}
                        value={range}
                        onChange={setRange}
                    />
                </div>
            }
        >
            {query.isPending && <LoadingState label="Loading application history…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {query.data && (
                <ResourceHistoryCharts
                    name={name}
                    history={query.data}
                    diskLabel="Block I/O"
                />
            )}
        </DetailSection>
    );
}
