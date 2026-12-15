import type { InfrastructureHost } from "@homelab/contracts/infrastructure";
import {
    ErrorNotice,
    LoadingState,
    SectionIcon,
    Select,
    TimeSeriesChart,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ChartLine } from "lucide-react";
import { useState } from "react";

import { hostHistoryOptions } from "../infrastructure/hostHistoryOptions";
import { resourceLabel } from "../operations/resourceLabel";

/** Plot six hours of observed compute activity for one physical host at a time.
 * @returns A bounded historical chart with an explicit host selector and source state.
 */
export function PhysicalHostHistory({
    hosts,
}: {
    readonly hosts: readonly InfrastructureHost[];
}) {
    const [choice, setChoice] = useState("");
    const host = hosts.find((item) => item.id === choice) ?? hosts[0];
    const history = useQuery({
        ...hostHistoryOptions(host?.id ?? "", "6h", null, null),
        enabled: Boolean(host),
    });
    if (!host) return null;
    return (
        <section aria-label="CPU history" className="flex min-w-0 flex-col gap-2">
            <div className="flex flex-wrap items-start justify-between gap-2">
                <div className="flex items-start gap-3">
                    <SectionIcon icon={ChartLine} className="h-7" />
                    <div>
                        <h3 className="text-base leading-7 font-semibold tracking-tight">
                            CPU history
                        </h3>
                        <p className="text-xs text-primary-400">Last 6 hours</p>
                    </div>
                </div>
                {hosts.length > 1 && (
                    <div className="max-w-36 min-w-0 flex-1 basis-24">
                        <Select
                            label="Chart host"
                            value={host.id}
                            options={hosts.map((item) => ({
                                value: item.id,
                                label: resourceLabel(item.name),
                            }))}
                            onChange={setChoice}
                        />
                    </div>
                )}
            </div>
            {history.isPending && <LoadingState label="Loading CPU history…" />}
            {history.isError && <ErrorNotice error={history.error} />}
            {history.data && (
                <TimeSeriesChart
                    fill
                    compact
                    label={`${resourceLabel(host.name)} CPU over the last six hours`}
                    series={history.data.cpu}
                    unit="percent"
                />
            )}
        </section>
    );
}
