import type { InfrastructureHistory } from "@homelab/contracts/infrastructure";
import { DetailFacts, HeadingLabel, TimeSeriesChart } from "@homelab/ui";
import { Cpu, HardDrive, MemoryStick, Network } from "lucide-react";
import type { ReactNode } from "react";

/**
 * Render the same resource chart layout for hosts and applications.
 * @returns Accessible, responsive charts with consistent units and missing-data presentation.
 */
export function ResourceHistoryCharts({
    name,
    history,
    readings,
    networkPicker,
    diskPicker,
    networkLabel = "Network",
    diskLabel = "Disk I/O",
}: {
    readonly name: string;
    readonly history: InfrastructureHistory | undefined;
    readonly readings?: Partial<
        Record<
            keyof Omit<InfrastructureHistory, "capturedAt">,
            { label?: string; items: readonly { label: string; value: string }[] }
        >
    >;

    readonly networkPicker?: ReactNode;
    readonly diskPicker?: ReactNode;
    readonly networkLabel?: string;
    readonly diskLabel?: string;
}) {
    return (
        <div className="@container/history">
            <div className="grid gap-x-6 gap-y-4 @min-[38rem]/history:grid-cols-2">
                {(
                    [
                        { key: "cpu", icon: Cpu, label: "CPU usage", unit: "percent" },
                        {
                            key: "memory",
                            icon: MemoryStick,
                            label: "Memory usage",
                            unit: "bytes",
                        },
                        {
                            key: "network",
                            icon: Network,
                            label: networkLabel,
                            selection: networkPicker,
                            title: "Network",
                            unit: "bytes/s",
                        },
                        {
                            key: "disk",
                            icon: HardDrive,
                            label: diskLabel,
                            selection: diskPicker,
                            title: "Disk I/O",
                            unit: "bytes/s",
                        },
                    ] as const
                ).map((chart) => {
                    const extra = readings?.[chart.key];
                    const picker = "selection" in chart && chart.selection;
                    const label = picker && "title" in chart ? chart.title : chart.label;
                    if (!history && !picker && (extra?.items.length ?? 0) === 0)
                        return null;
                    return (
                        <section
                            key={chart.key}
                            className="min-w-0 border-b border-primary-700/70 pb-3"
                        >
                            <div className="mb-2 flex min-h-9 flex-wrap items-center justify-between gap-2">
                                <h4 className="min-w-0 text-sm font-semibold wrap-anywhere">
                                    <HeadingLabel icon={chart.icon} size={18}>
                                        {label}
                                    </HeadingLabel>
                                </h4>
                                {picker}
                            </div>
                            {history && (
                                <TimeSeriesChart
                                    label={`${name}: ${chart.label}`}
                                    compact
                                    series={history[chart.key]}
                                    unit={chart.unit}
                                    capacityKey={
                                        chart.key === "memory"
                                            ? "memoryCapacity"
                                            : undefined
                                    }
                                />
                            )}
                            {extra && extra.items.length > 0 && (
                                <div className="mt-2 flex flex-wrap items-baseline gap-x-3 gap-y-1 text-xs">
                                    {extra.label && (
                                        <span className="text-primary-400">
                                            {extra.label}
                                        </span>
                                    )}
                                    <DetailFacts layout="inline" items={extra.items} />
                                </div>
                            )}
                        </section>
                    );
                })}
            </div>
        </div>
    );
}
