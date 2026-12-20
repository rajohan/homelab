import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { CalendarEvent } from "@homelab/contracts/miraCalendar";
import { Badge, formatDateTimeParts, OpenArrow } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { CalendarClock, Check, Clock3, ListTree, Radio } from "lucide-react";

import { useDetailLink } from "../../layout/detailLink";
import { incidentTitle } from "../alerts/incidentTitle";
import { InventoryRow } from "../operations/InventoryRow";
import { resourceLabel } from "../operations/resourceLabel";
import { calendarEventTime } from "./calendarDays";
import { maintenanceSummary } from "./maintenanceScope";

type Matches = NonNullable<ToolContracts["calendar_list"]["output"]["incidents"]>;

function display(item: Matches[number], stale: boolean, finished: boolean, end: number) {
    if (item.state === "resolved") return ["Resolved", "positive"] as const;
    if (stale) return ["Unknown", "neutral"] as const;
    if (item.state === "suppressed") return ["Suppressed", "neutral"] as const;
    if (item.severity === "error") return ["Critical", "danger"] as const;
    if (finished && Date.parse(item.observedAt) < end)
        return ["Rechecking", "neutral"] as const;
    if (finished) return ["Still open", "warning"] as const;
    return item.severity === "warning"
        ? (["Warning", "warning"] as const)
        : (["Active", "info"] as const);
}

/** Separate a planned interruption from the actual incident state.
 * @param props - A versioned calendar entry and its current, permission-checked matches.
 * @returns An editable schedule, exact deferral scope and links to recorded episodes. */
export function MaintenanceRow({
    event,
    now,
    onEdit,
    selected,
    stale,
    incidents,
}: {
    readonly event: CalendarEvent;
    readonly now: number;
    readonly onEdit: () => void;
    readonly selected: boolean;
    readonly stale: boolean;
    readonly incidents: Matches;
}) {
    const detail = useDetailLink();
    const scope = event.maintenance;
    if (!scope) return null;
    const start = Date.parse(event.startsAt);
    const end = Date.parse(event.endsAt);
    const live = start <= now && now < end;
    const finished = end <= now;
    const phase = finished ? "Ended" : "Planned";
    const inactiveIcon = finished ? Check : CalendarClock;
    const Icon = live ? Radio : inactiveIcon;
    const [date, from] = formatDateTimeParts(start);
    const [toDay, to] = formatDateTimeParts(end);
    const remaining = (incidents[0]?.total ?? 0) - incidents.length;
    return (
        <div className="maintenance-entry min-w-0">
            <InventoryRow
                id={"window-" + event.id}
                title={event.title}
                icon={
                    <Icon
                        aria-hidden="true"
                        size={18}
                        className={live ? "text-accent-300" : "text-primary-400"}
                    />
                }
                onSelect={onEdit}
                selected={selected}
                status={
                    <Badge tone={live ? "info" : "neutral"}>
                        {live ? "Active" : phase}
                    </Badge>
                }
                description={
                    (event.createdBy === "system" ? "Automatic · " : "") +
                    maintenanceSummary(scope)
                }
                time={null}
                timeLabel={
                    <span className="inline-flex flex-wrap items-center gap-x-1.5 gap-y-1">
                        <Clock3 size={13} aria-hidden="true" />
                        <span>{date}</span>
                        <span className="text-primary-200">
                            {toDay === date ? (
                                calendarEventTime(event)
                            ) : (
                                <>
                                    {from.slice(0, 5)} – {toDay} {to.slice(0, 5)}
                                </>
                            )}
                        </span>
                        {live && (
                            <span className="h-1 w-full rounded-full bg-white/8">
                                <span
                                    className="block h-full rounded-full bg-accent-400 transition-[width] motion-reduce:transition-none"
                                    style={{
                                        width: `${((now - start) / (end - start)) * 100}%`,
                                    }}
                                />
                            </span>
                        )}
                    </span>
                }
            >
                {scope.deferRules.length > 0 && (
                    <span className="wrap-anywhere">
                        {scope.deferRules.length === 1
                            ? "Deferral rule · " + incidentTitle(scope.deferRules[0]!)
                            : `${scope.deferRules.length} deferral rules`}
                    </span>
                )}
            </InventoryRow>
            {incidents.length > 0 && (
                <div className="maintenance-incidents @container/incidents">
                    <h4 className="flex items-center gap-2 pb-2 text-xs font-medium text-primary-300">
                        <ListTree size={15} aria-hidden="true" />
                        Related incidents
                    </h4>
                    <div className="divide-y divide-white/8 overflow-hidden rounded-lg bg-white/4">
                        {incidents.map((item) => {
                            const outdated =
                                stale || now - Date.parse(item.observedAt) >= 180_000;
                            const [status, tone] = display(item, outdated, finished, end);
                            return (
                                <Link
                                    key={item.id}
                                    {...detail({ kind: "incident", id: item.id })}
                                    className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto_auto] items-start gap-x-2 gap-y-1 p-3 text-sm transition-colors hover:bg-white/6 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-reduce:transition-none @max-[15rem]/incidents:grid-cols-[minmax(0,1fr)_auto] @max-[15rem]/incidents:p-2"
                                >
                                    <span className="min-w-0 wrap-anywhere text-primary-100">
                                        {incidentTitle(item.name)}
                                    </span>
                                    <span className="col-span-full row-start-2 text-xs text-primary-300 @max-[15rem]/incidents:row-start-3">
                                        {[item.host, item.service]
                                            .filter(Boolean)
                                            .map((value) => resourceLabel(value))
                                            .join(" · ")}
                                    </span>
                                    {live &&
                                        item.eligible &&
                                        item.state === "active" &&
                                        !outdated && (
                                            <span className="col-span-full row-start-3 text-xs text-primary-300 @max-[15rem]/incidents:row-start-4">
                                                New investigations deferred
                                            </span>
                                        )}
                                    <Badge
                                        className="self-start @max-[15rem]/incidents:col-start-1 @max-[15rem]/incidents:row-start-2"
                                        tone={tone}
                                    >
                                        {status}
                                    </Badge>
                                    <OpenArrow className="mt-0.5 text-primary-400" />
                                </Link>
                            );
                        })}
                        {remaining > 0 && (
                            <p className="p-3 text-xs text-primary-300">
                                Showing {incidents.length} of{" "}
                                {incidents.length + remaining} incidents · Active first
                            </p>
                        )}
                    </div>
                </div>
            )}
        </div>
    );
}
