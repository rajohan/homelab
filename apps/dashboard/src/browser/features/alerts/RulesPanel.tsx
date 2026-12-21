import {
    BreakableName,
    EmptyState,
    formatMetric,
    InventoryToolbar,
    QueryStatus,
    ScrollList,
    SortControl,
    Timestamp,
    useInventorySort,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Activity, BellRing, CircleAlert, Timer } from "lucide-react";
import { useState } from "react";

import { ObservationBadge } from "../operations/ObservationBadge";
import { useExpired } from "../operations/useExpired";
import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { monitoringRules } from "./incidentQueries";
import { incidentTitle } from "./incidentTitle";
import { monitoringState } from "./monitoringState";
import { RuleStatus } from "./RuleStatus";

const filters = [
    ["all", "All rules", Activity],
    ["attention", "Needs attention", CircleAlert],
    ["firing", "Firing", BellRing],
    ["pending", "Pending", Timer],
] as const;

/** Search and filter the complete monitoring inventory independently of incident delivery.
 * @returns Current rule health, evaluation cadence and alert delay for each matching rule.
 */
export function RulesPanel() {
    const [search, setSearch] = useState("");
    const [chosen, setFilter] = useState<(typeof filters)[number][0]>("all");
    const query = useQuery(monitoringRules);
    const data = query.data;
    const inventory = data?.inventory;
    const expired = useExpired(
        Math.min(Date.parse(inventory?.capturedAt ?? ""), query.dataUpdatedAt) + 180_000
    );
    const stale =
        !data?.configured || query.isError || data.stale || expired || !inventory;
    const rules = inventory?.rules ?? [];
    const filter = stale ? "all" : chosen;
    const matches = (rule: (typeof rules)[number], key: typeof filter) => {
        if (key === "all") return true;
        const state = monitoringState(rule, stale);
        if (key === "attention") return state !== "inactive" && state !== "heartbeat";
        return state === key;
    };
    const needle = search.trim().toLowerCase();
    const rows = rules.filter(
        (rule) =>
            matches(rule, filter) &&
            `${rule.name} ${incidentTitle(rule.name)} ${rule.group}`
                .toLowerCase()
                .includes(needle)
    );
    const { ordered, control } = useInventorySort(rows, [
        { label: "Rule", value: (row) => row.name },
        { label: "Group", value: (row) => row.group },
        {
            label: "Status",
            value: (row) => (stale ? null : monitoringState(row, stale)),
        },
        { label: "Evaluation interval", value: (row) => row.intervalSeconds },
        { label: "Alert delay", value: (row) => row.durationSeconds },
        { label: "Last evaluated", value: (row) => row.lastEvaluationAt },
    ]);
    return (
        <div className="incident-workspace">
            {inventory && (
                <fieldset
                    className="incident-counts rule-counts"
                    aria-label="Rule status"
                >
                    {filters.map(([key, label, Icon]) => {
                        const tone =
                            key === "firing" ? "text-rose-400" : "text-amber-300";
                        const unknown = stale && key !== "all";
                        const amount = rules.filter((rule) => matches(rule, key)).length;
                        return (
                            <button
                                type="button"
                                key={key}
                                aria-pressed={filter === key}
                                disabled={
                                    unknown ||
                                    (!amount && key !== "all" && key !== filter)
                                }
                                onClick={() => setFilter(key === filter ? "all" : key)}
                            >
                                <span>
                                    <Icon aria-hidden="true" size={15} />
                                    {label}
                                </span>
                                <strong
                                    className={
                                        amount && !unknown && key !== "all"
                                            ? tone
                                            : undefined
                                    }
                                >
                                    {unknown ? "—" : amount}
                                </strong>
                            </button>
                        );
                    })}
                </fieldset>
            )}
            <InventoryToolbar
                icon={Activity}
                title="Rules"
                badge={
                    data && (
                        <ObservationBadge
                            configured={data.configured}
                            available={Boolean(inventory)}
                            stale={stale}
                        />
                    )
                }
                order={<SortControl label="monitoring rules" {...control} />}
                search={
                    <ViewSearch
                        views={{
                            section: "rules",
                            order: control,
                            choices: {
                                status: choice(
                                    chosen,
                                    filters.map(([value]) => value),
                                    setFilter
                                ),
                            },
                        }}
                        label="Search monitoring rules"
                        placeholder="Rule or group…"
                        clearLabel="Clear rule search"
                        value={search}
                        onChange={setSearch}
                    />
                }
            />
            {rows.length > 0 ? (
                <ScrollList
                    label="Monitoring rules"
                    framed
                    className="rounded-none border-0 bg-transparent"
                    rows={ordered}
                    getKey={(row) => row.id}
                    renderItem={(row) => (
                        <div className="incident-line rule-line">
                            <Activity
                                size={18}
                                aria-hidden="true"
                                className="text-primary-400"
                            />
                            <div className="incident-name">
                                <span className="font-medium" title={row.name}>
                                    <BreakableName>
                                        {incidentTitle(row.name)}
                                    </BreakableName>
                                </span>
                                <span className="text-xs wrap-anywhere text-primary-400">
                                    {row.group}
                                </span>
                            </div>
                            <div className="incident-when">
                                <span>Last evaluated</span>
                                {row.lastEvaluationAt ? (
                                    <Timestamp value={row.lastEvaluationAt} />
                                ) : (
                                    "Not reported"
                                )}
                            </div>
                            <div className="rule-cadence">
                                <span>
                                    Every {formatMetric(row.intervalSeconds, "seconds")}
                                </span>
                                <span>
                                    Delay {formatMetric(row.durationSeconds, "seconds")}
                                </span>
                            </div>
                            <span className="incident-state">
                                <RuleStatus rule={row} stale={stale} />
                            </span>
                        </div>
                    )}
                />
            ) : (
                <div className="p-4 sm:p-5">
                    <QueryStatus query={query} label="Loading monitoring rules…" />
                    {query.isSuccess && (
                        <EmptyState
                            icon={Activity}
                            message={
                                needle || filter !== "all"
                                    ? "No matching monitoring rules."
                                    : "No monitoring rule inventory is available."
                            }
                        />
                    )}
                </div>
            )}
        </div>
    );
}
