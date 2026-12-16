import { EmptyState, Inspector, Select } from "@homelab/ui";
import { Boxes, PackageCheck, RefreshCw } from "lucide-react";
import { Activity, useState } from "react";

import { AskMira } from "../operator/AskMira";
import { AutomaticUpdates } from "./AutomaticUpdates";
import { RestartStatus } from "./RestartStatus";
import { type PackageFilter, SoftwareUpdates } from "./SoftwareUpdates";
import type { UpdateSource } from "./updateInventoryQuery";

/** A source can also own shared toolchains that have their own inventory and policies. */
export interface SourceSelection {
    readonly source: string;
    readonly category: "all" | "software" | "toolchains";
    readonly show: PackageFilter;
}

/**
 * Browse the selected source independently of changes to the surrounding directory.
 * @param props - Latest sources, stable source and category, navigation and freshness.
 * @returns A single scrollable inventory or policy list anchored to its original source.
 */
export function SourceInventory({
    sources,
    selection,
    unavailable,
    onSelect,
    onClose,
}: {
    readonly sources: readonly UpdateSource[];
    readonly selection: SourceSelection;
    readonly unavailable: boolean;
    readonly onSelect: (item: SourceSelection) => void;
    readonly onClose: () => void;
}) {
    const [policies, setPolicies] = useState(false);
    const options = sources.flatMap((item) => {
        const categories = item.report?.coveredKinds.includes("runtime")
            ? (["all", "software", "toolchains"] as const)
            : (["all"] as const);
        return categories.map((category) => ({
            value: JSON.stringify([item.id, category]),
            label:
                category === "all"
                    ? item.label
                    : item.label +
                      (category === "toolchains" ? " · Toolchains" : " · Software"),
            source: item.id,
            category,
            item,
        }));
    });
    const selected = options.find(
        (item) => item.source === selection.source && item.category === selection.category
    );
    return (
        <Inspector
            title={
                selected
                    ? selected.label + (policies ? " · Automatic updates" : " · Packages")
                    : "Software inventory"
            }
            compactTitle={null}
            icon={PackageCheck}
            listSort
            triggerId={"update-source-" + selection.source}
            returnTo="update sources"
            navigation={
                selected && (
                    <AskMira
                        subject={{
                            kind: "update",
                            name: selected.label,
                            id: selection.source,
                            at: selected.item.report?.capturedAt,
                            status:
                                unavailable || selected.item.stale ? "Stale" : undefined,
                        }}
                    />
                )
            }
            onClose={onClose}
        >
            {selected ? (
                <div className="space-y-4">
                    <div className="flex flex-wrap items-center gap-2">
                        <Select
                            label="Software source"
                            className="min-w-0 flex-[1_1_14rem]"
                            compact
                            icon={PackageCheck}
                            value={selected.value}
                            onChange={(value) => {
                                const next = options.find((item) => item.value === value);
                                if (next)
                                    onSelect({
                                        source: next.source,
                                        category: next.category,
                                        show: selection.show,
                                    });
                            }}
                            options={options}
                        />
                        <RestartStatus
                            observation={selected.item.restart}
                            unavailable={unavailable}
                        />
                    </div>
                    <fieldset
                        aria-label="Inventory view"
                        className="grid grid-cols-2 gap-1 rounded-xl border border-primary-700 bg-surface-card p-1"
                    >
                        {[
                            { label: "Packages", icon: Boxes, automatic: false },
                            { label: "Automatic", icon: RefreshCw, automatic: true },
                        ].map(({ label, icon: Icon, automatic }) => (
                            <button
                                key={label}
                                type="button"
                                aria-pressed={policies === automatic}
                                onClick={() => setPolicies(automatic)}
                                className="flex min-h-11 min-w-0 cursor-pointer items-center justify-center gap-2 rounded-lg px-1 text-sm font-medium wrap-anywhere text-primary-300 transition-colors hover:bg-white/5 aria-pressed:active-view motion-reduce:transition-none @max-[20rem]/inspector:text-xs"
                            >
                                <Icon
                                    size={16}
                                    aria-hidden="true"
                                    className="shrink-0 @max-[20rem]/inspector:hidden"
                                />
                                {label}
                            </button>
                        ))}
                    </fieldset>
                    {selected.category === "toolchains" && (
                        <p className="text-sm text-primary-400">
                            Update shared runtimes separately. Version-pinned projects
                            keep their existing runtime.
                        </p>
                    )}
                    {policies && (
                        <AutomaticUpdates
                            key={selected.value}
                            sourceLabel={selected.item.label}
                            source={selected.source}
                            category={selected.category}
                        />
                    )}
                    <Activity mode={policies ? "hidden" : "visible"}>
                        {selected.item.report && (
                            <SoftwareUpdates
                                key={JSON.stringify([selected.value, selection.show])}
                                initial={selection.show}
                                source={selected.source}
                                category={selected.category}
                                unavailable={unavailable || selected.item.stale}
                            />
                        )}
                        {!selected.item.report && (
                            <EmptyState message="Waiting for this source to report its first package inventory." />
                        )}
                    </Activity>
                </div>
            ) : (
                <EmptyState message="This software source is no longer available." />
            )}
        </Inspector>
    );
}
