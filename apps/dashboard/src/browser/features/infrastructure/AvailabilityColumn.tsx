import { type AvailabilityPeriod, Button, EmptyState, Select } from "@homelab/ui";
import { Boxes, ListRestart, Server } from "lucide-react";

import { AvailabilityReadings } from "./AvailabilityReadings";
import type { AvailabilityResource } from "./availabilityResources";

/**
 * Resolve every choice to one stable resource identifier, even when the inventory changes.
 * @param props - Eligible resources, the selected identity and the comparison's common period.
 * @returns One resource picker and timeline, or an explicit recovery action for a removed target.
 */
export function AvailabilityColumn({
    items,
    selected,
    period,
    compact,
    onChange,
    label,
}: {
    readonly items: readonly AvailabilityResource[];
    readonly selected: string;
    readonly compact: boolean;
    readonly period: AvailabilityPeriod;
    readonly onChange: (value: string) => void;
    readonly label: string;
}) {
    const current = items.find((item) => item.key === selected);
    if (!current) {
        const next = items[0];
        return (
            <div className="row-span-2 space-y-3">
                <EmptyState message="This resource is no longer in the inventory." />
                {next && (
                    <Button
                        variant="secondary"
                        icon={ListRestart}
                        onClick={() => onChange(next.key)}
                    >
                        Select {next.label}
                    </Button>
                )}
            </div>
        );
    }
    const category = items.filter((item) => item.category === current.category);
    const options = category.filter((item) => item.group === current.group);
    const groups = Map.groupBy(category, (item) => item.group);
    const categories = Map.groupBy(items, (item) => item.category);
    const fields = groups.size > 1;
    return (
        <section
            aria-label={label + " · " + current.label}
            className="row-span-2 grid min-w-0 grid-rows-subgrid gap-y-3 self-stretch"
        >
            <div className="@container/selection grid min-w-0 content-start gap-2">
                <div
                    className={`grid min-w-0 gap-2 ${fields ? "@min-[27rem]/selection:grid-cols-2 @min-[33rem]/selection:grid-cols-[minmax(0,1.2fr)_minmax(0,0.8fr)_minmax(0,1fr)]" : "@min-[27rem]/selection:grid-cols-2"}`}
                >
                    <Select
                        label="Resource category"
                        icon={Boxes}
                        value={current.category}
                        options={Array.from(categories.keys(), (name) => ({
                            value: name,
                            label: name,
                        }))}
                        onChange={(value) => {
                            const first = categories.get(value)?.[0];
                            if (first) onChange(first.key);
                        }}
                    />
                    {fields && (
                        <Select
                            label="Host or service group"
                            value={current.group}
                            icon={Server}
                            options={Array.from(groups.keys(), (name) => ({
                                value: name,
                                label: name || "No host reported",
                            }))}
                            onChange={(value) => {
                                const first = groups.get(value)?.[0];
                                if (first) onChange(first.key);
                            }}
                        />
                    )}
                    <Select
                        label="Monitored resource"
                        icon={current.icon}
                        value={current.key}
                        onChange={onChange}
                        className={
                            fields
                                ? "@min-[27rem]/selection:@max-[33rem]/selection:col-span-full"
                                : ""
                        }
                        options={options.map((item) => ({
                            value: item.key,
                            label:
                                fields || !item.group
                                    ? item.label
                                    : item.label + " · " + item.group,
                        }))}
                    />
                </div>
                <h3 className="sr-only">
                    {[current.label, current.group].filter(Boolean).join(" · ")}
                </h3>
            </div>
            <div className="min-w-0 self-start">
                <AvailabilityReadings
                    kind={current.kind}
                    id={current.id}
                    period={period}
                    breakdown={compact ? "summary" : "list"}
                />
            </div>
        </section>
    );
}
