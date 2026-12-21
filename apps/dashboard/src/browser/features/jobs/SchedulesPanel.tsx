import { describeSchedule, type ScheduleSummary } from "@homelab/contracts/operations";
import {
    Badge,
    EmptyState,
    InventoryToolbar,
    isCancellation,
    queryRefresh,
    QueryStatus,
    ScrollList,
    SortControl,
    Toast,
    type ToastMessage,
    useInventorySort,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { CalendarClock, RefreshCw, Server, Settings2 } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { InventoryRow } from "../operations/InventoryRow";
import { ViewSearch } from "../operator/ViewSearch";
import { DisableScheduleDialog } from "./DisableScheduleDialog";
import { jobIcon } from "./jobIcon";
import { jobStateLabels } from "./jobPresentation";
import { ScheduleActions } from "./ScheduleActions";
import { ScheduleEditor } from "./ScheduleEditor";
import { ScheduleHistory } from "./ScheduleHistory";
import { scheduleRows } from "./scheduleRows";

const next = (row: ScheduleSummary) => (row.enabled ? row.nextRunAt : row.disabledUntil);
const target = (row: ScheduleSummary) => row.label.replace(/^Check restart status: /, "");
function scheduleTitle(
    row: ScheduleSummary,
    owner: ScheduleSummary | undefined,
    nested: boolean
) {
    const label = nested ? target(row) : row.label;
    if (!owner) return label;
    const suffix = " on " + target(owner);
    return label.length > suffix.length &&
        label.toLowerCase().endsWith(suffix.toLowerCase())
        ? label.slice(0, -suffix.length)
        : label;
}

/**
 * List registered jobs with scheduling intent, manual actions and a per-job inspector.
 * @returns A live schedule inventory; disabled schedules are neutral, not failures.
 */
export function SchedulesPanel() {
    const [search, setSearch] = useState("");
    const [expanded, setExpanded] = useState(false);
    const [host, setHost] = useState<string>();
    const [toast, setToast] = useState<ToastMessage>();
    const [selected, setSelected] = useInspectorSelection<{
        schedule: ScheduleSummary;
        kind: "edit" | "pause" | "history";
    }>();
    const history = (schedule: ScheduleSummary) =>
        setSelected({ schedule, kind: "history" });
    const query = useQuery({
        queryKey: ["operations", "schedules"],
        queryFn: ({ signal }) => api.schedules.list.query(undefined, { signal }),
        ...queryRefresh("fast"),
        retry: false,
    });
    const needle = search.trim().toLowerCase();
    const stale = query.isRefetchError;
    const current =
        selected && query.data?.find((row) => row.id === selected.schedule.id);

    const rows = (query.data ?? []).filter((row) =>
        [
            row.action,
            row.label,
            row.description,
            describeSchedule(row.schedule),
            row.enabled ? "enabled" : "disabled",
            row.disableReason,
            row.resourceClass,
            row.activeRun?.state,
        ]
            .join(" ")
            .toLowerCase()
            .includes(needle)
    );
    const { ordered, control } = useInventorySort(
        rows,
        [
            { label: "Job", value: (row) => row.label },
            { label: "Status", value: (row) => row.enabled },
            { label: "Work size", value: (row) => row.resourceClass },
            { label: "Schedule", value: (row) => describeSchedule(row.schedule) },
            { label: "Next run", value: (row) => next(row) },
            { label: "Disable reason", value: (row) => row.disableReason },
        ],
        "Next run"
    );
    return (
        <>
            <InventoryToolbar
                title="Schedules"
                icon={CalendarClock}
                badge={stale && <Badge tone="warning">Stale</Badge>}
                order={<SortControl label="Job schedules" {...control} />}
                search={
                    <ViewSearch
                        views={{ section: "schedules", order: control }}
                        label="Search schedules"
                        placeholder="Find a schedule…"
                        value={search}
                        onChange={setSearch}
                    />
                }
            />
            <div className="space-y-3 p-4 empty:hidden sm:p-5">
                <QueryStatus query={query} label="Loading schedules…" />
                {query.isSuccess && rows.length === 0 && (
                    <EmptyState
                        icon={CalendarClock}
                        message={
                            needle
                                ? "No matching schedules."
                                : "No job schedules registered."
                        }
                    />
                )}
            </div>
            <ScrollList
                label="Job schedules"
                framed
                className="rounded-none border-0 bg-transparent"
                rows={scheduleRows(
                    ordered,
                    query.data ?? [],
                    expanded,
                    host,
                    Boolean(needle)
                )}
                getKey={(row) => row.id}
                triggerPrefix="schedule"
                renderItem={(item) => {
                    if ("checks" in item) {
                        return (
                            <InventoryRow
                                id="schedule-restart-checks"
                                title="Check restart status"
                                icon={<RefreshCw size={18} />}
                                expanded={expanded}
                                onSelect={() => setExpanded(!expanded)}
                                time={item.nextRun}
                                timeLabel={item.nextRun && "Next"}
                                status={
                                    <Badge
                                        tone={
                                            item.disabled || stale
                                                ? "neutral"
                                                : "positive"
                                        }
                                    >
                                        {item.disabled
                                            ? `${item.disabled} disabled`
                                            : "Enabled"}
                                    </Badge>
                                }
                            >
                                <span>
                                    {item.checks}{" "}
                                    {item.checks === 1 ? "schedule" : "schedules"}
                                </span>
                                {item.services > 0 && (
                                    <span>
                                        {item.services}{" "}
                                        {item.services === 1 ? "service" : "services"}{" "}
                                        included
                                    </span>
                                )}
                                {!stale && item.active > 0 && (
                                    <span className="text-accent-300">
                                        {item.active} active
                                    </span>
                                )}
                            </InventoryRow>
                        );
                    }
                    const { schedule: row, owner, members, nested } = item;
                    const groupIcon = owner ? Settings2 : Server;
                    const Icon = owner || members ? groupIcon : jobIcon(row.action);
                    const groupClass = owner ? "schedule-service" : "schedule-check";
                    const when = next(row);
                    const disabled = when ? "Resumes" : "Disabled indefinitely";
                    return (
                        <div className={nested || owner ? groupClass : undefined}>
                            <InventoryRow
                                title={scheduleTitle(row, owner, !!nested)}
                                id={"schedule-" + row.id}
                                expanded={members ? row.action === host : undefined}
                                selected={selected?.schedule.id === row.id}
                                onSelect={() =>
                                    members
                                        ? setHost(
                                              row.action === host ? undefined : row.action
                                          )
                                        : history(row)
                                }
                                icon={
                                    <Icon
                                        size={18}
                                        className={
                                            row.enabled ? undefined : "text-primary-400"
                                        }
                                    />
                                }
                                time={when}
                                timeLabel={row.enabled ? "Next" : disabled}
                                status={
                                    <Badge
                                        tone={
                                            row.enabled && !stale ? "positive" : "neutral"
                                        }
                                    >
                                        {row.enabled ? "Enabled" : "Disabled"}
                                    </Badge>
                                }
                                description={row.disableReason}
                                accessory={
                                    <ScheduleActions
                                        schedule={row}
                                        stale={stale}
                                        onHistory={
                                            members || owner
                                                ? () => history(owner ?? row)
                                                : undefined
                                        }
                                        onEdit={() =>
                                            setSelected({ schedule: row, kind: "edit" })
                                        }
                                        onDisable={() =>
                                            setSelected({ schedule: row, kind: "pause" })
                                        }
                                        onError={(error) =>
                                            setToast({
                                                id: Date.now(),
                                                message:
                                                    row.label + " · " + error.message,
                                                tone: isCancellation(error)
                                                    ? "neutral"
                                                    : "danger",
                                            })
                                        }
                                    />
                                }
                            >
                                <span className="text-primary-200">
                                    {describeSchedule(row.schedule)}
                                </span>
                                {Boolean(members) && (
                                    <span>
                                        {members} {members === 1 ? "service" : "services"}
                                    </span>
                                )}
                                {owner && (
                                    <span
                                        className="max-w-full truncate"
                                        title={target(owner)}
                                    >
                                        With {target(owner)}
                                    </span>
                                )}
                                {!owner && !members && (
                                    <span className="capitalize">
                                        <span className="sr-only">Work size </span>
                                        {row.resourceClass}
                                    </span>
                                )}
                                {row.activeRun && !stale && (
                                    <span className="text-accent-300">
                                        {jobStateLabels[row.activeRun.state]}
                                    </span>
                                )}
                            </InventoryRow>
                        </div>
                    );
                }}
            />
            <Toast toast={toast} onDismiss={() => setToast(undefined)} />
            {selected?.kind === "edit" && (
                <ScheduleEditor
                    key={selected.schedule.id + ":" + selected.schedule.version}
                    schedule={selected.schedule}
                    onClose={() => setSelected(undefined)}
                />
            )}
            {selected?.kind === "pause" && (
                <DisableScheduleDialog
                    key={selected.schedule.id + ":" + selected.schedule.version}
                    schedule={selected.schedule}
                    changed={current?.version !== selected.schedule.version}
                    onClose={() => setSelected(undefined)}
                />
            )}
            {selected?.kind === "history" && (
                <ScheduleHistory
                    key={selected.schedule.id}
                    schedule={current ?? selected.schedule}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </>
    );
}
