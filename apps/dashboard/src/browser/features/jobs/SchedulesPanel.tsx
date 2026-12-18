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
import { CalendarClock } from "lucide-react";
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

const next = (row: ScheduleSummary) => (row.enabled ? row.nextRunAt : row.disabledUntil);

/**
 * List registered jobs with scheduling intent, manual actions and a per-job inspector.
 * @returns A live schedule inventory; disabled schedules are neutral, not failures.
 */
export function SchedulesPanel() {
    const [search, setSearch] = useState("");
    const [toast, setToast] = useState<ToastMessage>();
    const [selected, setSelected] = useInspectorSelection<{
        schedule: ScheduleSummary;
        kind: "edit" | "pause" | "history";
    }>();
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
                rows={ordered}
                getKey={(row) => row.id}
                triggerPrefix="schedule"
                renderItem={(row) => {
                    const Icon = jobIcon(row.action);
                    const when = next(row);
                    const disabled = when ? "Resumes" : "Disabled indefinitely";
                    return (
                        <InventoryRow
                            title={row.label}
                            id={"schedule-" + row.id}
                            selected={selected?.schedule.id === row.id}
                            onSelect={() =>
                                setSelected({ schedule: row, kind: "history" })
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
                                    tone={row.enabled && !stale ? "positive" : "neutral"}
                                >
                                    {row.enabled ? "Enabled" : "Disabled"}
                                </Badge>
                            }
                            description={row.disableReason}
                            accessory={
                                <ScheduleActions
                                    schedule={row}
                                    stale={stale}
                                    onEdit={() =>
                                        setSelected({ schedule: row, kind: "edit" })
                                    }
                                    onDisable={() =>
                                        setSelected({ schedule: row, kind: "pause" })
                                    }
                                    onError={(error) =>
                                        setToast({
                                            id: Date.now(),
                                            message: row.label + " · " + error.message,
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
                            <span className="capitalize">
                                <span className="sr-only">Work size </span>
                                {row.resourceClass}
                            </span>
                            {row.activeRun && !stale && (
                                <span className="text-accent-300">
                                    {jobStateLabels[row.activeRun.state]}
                                </span>
                            )}
                        </InventoryRow>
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
