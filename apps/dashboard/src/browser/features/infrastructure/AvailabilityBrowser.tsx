import type { InfrastructureInventory } from "@homelab/contracts/infrastructure";
import {
    type AvailabilityPeriod,
    availabilityRanges,
    Button,
    Card,
    ChoiceBar,
    EmptyState,
    SectionHeader,
    useMediaQuery,
} from "@homelab/ui";
import { ChartNoAxesCombined, Columns2, X } from "lucide-react";
import { useState } from "react";

import { AvailabilityColumn } from "./AvailabilityColumn";
import { availabilityResources } from "./availabilityResources";

/**
 * Compare two selected histories over one shared range without polling the entire inventory.
 * @param props - The current set of resources from which the two histories are selected.
 * @returns A single-resource analysis or two independently loadable, aligned timelines.
 */
export function AvailabilityBrowser({
    inventory,
}: {
    readonly inventory: InfrastructureInventory;
}) {
    const resources = availabilityResources(inventory);
    const [primary, setPrimary] = useState(resources[0]?.key);
    const [secondary, setSecondary] = useState<string>();
    const [period, setPeriod] = useState<AvailabilityPeriod>("day");
    const comparing = secondary !== undefined;
    // In a stacked comparison, don't bury the second graph below a long outage log.
    const narrow = useMediaQuery("(width < 75rem)");
    const compact = comparing && narrow;
    const selected = primary ?? resources[0]?.key;
    const reference = resources.find((item) => item.key === selected);
    function compare() {
        if (comparing) {
            setSecondary(undefined);
            return;
        }
        const peers = resources.filter((item) => item.key !== selected);
        const other =
            peers.find((item) => item.category === reference?.category) ?? peers[0];
        if (other) {
            setPrimary(selected);
            setSecondary(other.key);
        }
    }
    function changePrimary(next: string) {
        if (next === secondary) setSecondary(reference?.key);
        setPrimary(next);
    }
    return (
        <Card
            className="@container/availability"
            header={
                <div className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-2 @min-[40rem]/availability:grid-cols-[minmax(0,1fr)_minmax(0,17rem)_auto]">
                    <SectionHeader icon={ChartNoAxesCombined} title="Availability" />
                    {selected && (
                        <div className="order-last col-span-full min-w-0 @min-[40rem]/availability:order-0 @min-[40rem]/availability:col-span-1 [&_button]:px-1">
                            <ChoiceBar
                                fullWidth
                                label="Status history range"
                                value={period}
                                options={availabilityRanges}
                                onChange={setPeriod}
                            />
                        </div>
                    )}
                    {(comparing || (reference && resources.length > 1)) && (
                        <Button
                            size="sm"
                            variant="secondary"
                            icon={comparing ? X : Columns2}
                            aria-pressed={comparing}
                            title={comparing ? "End comparison" : "Compare"}
                            className="max-sm:size-10 max-sm:px-0"
                            onClick={compare}
                        >
                            <span className="max-sm:sr-only">
                                {comparing ? "End comparison" : "Compare"}
                            </span>
                        </Button>
                    )}
                </div>
            }
        >
            {selected ? (
                <div
                    className={
                        "grid min-w-0 items-start gap-x-4 gap-y-3 pt-3 " +
                        (comparing ? "@min-[54rem]/availability:grid-cols-2" : "")
                    }
                >
                    <AvailabilityColumn
                        items={resources}
                        selected={selected}
                        compact={compact}
                        period={period}
                        onChange={changePrimary}
                        label="Resource"
                    />
                    {secondary && (
                        <AvailabilityColumn
                            items={resources.filter((item) => item.key !== selected)}
                            selected={secondary}
                            compact={compact}
                            period={period}
                            onChange={setSecondary}
                            label="Comparison"
                        />
                    )}
                </div>
            ) : (
                <div className="pt-3">
                    <EmptyState message="No monitored resources have been reported." />
                </div>
            )}
        </Card>
    );
}
