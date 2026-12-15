import { describeSchedule, type ScheduleSummary } from "@homelab/contracts/operations";
import {
    Badge,
    EmptyState,
    FeedRow,
    isCancellation,
    queryRefresh,
    QueryStatus,
    SectionPanel,
    SortedList,
    Timestamp,
    Toast,
    type ToastMessage,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { CalendarClock } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { ScheduleActions } from "./ScheduleActions";
import { ScheduleDialog } from "./ScheduleDialog";
import { ScheduleHistory } from "./ScheduleHistory";

/**
 * List registered jobs with scheduling intent, manual actions and a per-job inspector.
 * @returns A live schedule inventory; disabled schedules are neutral, not failures.
 */
export function SchedulesPanel() {
    const [toast, setToast] = useState<ToastMessage>();
    const [selected, setSelected] = useState<{
        schedule: ScheduleSummary;
        edit: boolean;
    }>();
    const query = useQuery({
        queryKey: ["operations", "schedules"],
        queryFn: ({ signal }) => api.schedules.list.query(undefined, { signal }),
        ...queryRefresh("fast"),
        retry: false,
    });
    return (
        <>
            <SectionPanel
                listSort
                icon={CalendarClock}
                title="Schedules"
                badge={query.isRefetchError && <Badge tone="warning">Stale</Badge>}
            >
                <QueryStatus query={query} label="Loading schedules…" />
                {query.isSuccess && query.data.length === 0 && (
                    <EmptyState message="No job schedules registered." />
                )}
                {query.data && query.data.length > 0 && (
                    <SortedList
                        label="Job schedules"
                        framed
                        rows={query.data}
                        getKey={(row) => row.id}
                        fields={[
                            { value: "job", label: "Job", by: (row) => row.label },
                            { value: "state", label: "Status", by: (row) => row.enabled },
                            {
                                value: "size",
                                label: "Work size",
                                by: (row) => row.resourceClass,
                            },
                            {
                                value: "schedule",
                                label: "Schedule",
                                by: (row) => describeSchedule(row.schedule),
                            },
                            {
                                value: "next",
                                label: "Next run",
                                by: (row) => row.nextRunAt,
                            },
                            {
                                value: "reason",
                                label: "Disable reason",
                                by: (row) => row.disableReason,
                            },
                        ]}
                        renderItem={(row) => {
                            const next = row.enabled ? row.nextRunAt : row.disabledUntil;
                            return (
                                <FeedRow
                                    render={(props) => (
                                        <button
                                            {...props}
                                            type="button"
                                            onClick={() =>
                                                setSelected({
                                                    schedule: row,
                                                    edit: false,
                                                })
                                            }
                                        />
                                    )}
                                    icon={
                                        <CalendarClock
                                            className={
                                                row.enabled
                                                    ? "text-accent-300"
                                                    : "text-primary-400"
                                            }
                                        />
                                    }
                                    status={
                                        <Badge
                                            tone={
                                                row.enabled && !query.isRefetchError
                                                    ? "positive"
                                                    : "neutral"
                                            }
                                        >
                                            {row.enabled ? "Enabled" : "Disabled"}
                                        </Badge>
                                    }
                                    detail={
                                        <span className="mt-0.5 grid gap-1 text-xs leading-5 text-primary-400">
                                            <span className="flex flex-wrap gap-x-3">
                                                <span className="text-primary-300">
                                                    {describeSchedule(row.schedule)}
                                                </span>
                                                {next ? (
                                                    <span className="flex min-w-0 flex-wrap gap-x-1">
                                                        {row.enabled ? "Next" : "Resumes"}
                                                        <Timestamp value={next} />
                                                    </span>
                                                ) : (
                                                    <span>Disabled indefinitely</span>
                                                )}
                                                <span className="capitalize">
                                                    <span className="sr-only">
                                                        Work size{" "}
                                                    </span>
                                                    {row.resourceClass}
                                                </span>
                                            </span>
                                            {row.disableReason && (
                                                <span>{row.disableReason}</span>
                                            )}
                                        </span>
                                    }
                                    accessory={
                                        <ScheduleActions
                                            onEdit={() =>
                                                setSelected({ schedule: row, edit: true })
                                            }
                                            schedule={row}
                                            onError={(error) =>
                                                setToast({
                                                    id: Date.now(),
                                                    message: `${row.label} · ${error.message}`,
                                                    tone: isCancellation(error)
                                                        ? "neutral"
                                                        : "danger",
                                                })
                                            }
                                        />
                                    }
                                >
                                    <span className="font-medium">
                                        <span className="sr-only">Open history for </span>
                                        {row.label}
                                    </span>
                                </FeedRow>
                            );
                        }}
                    />
                )}
            </SectionPanel>
            <Toast toast={toast} onDismiss={() => setToast(undefined)} />
            {selected?.edit ? (
                <ScheduleDialog
                    key={selected.schedule.id}
                    schedule={selected.schedule}
                    onClose={() => setSelected(undefined)}
                />
            ) : (
                selected && (
                    <ScheduleHistory
                        key={selected.schedule.id}
                        schedule={
                            query.data?.find((row) => row.id === selected.schedule.id) ??
                            selected.schedule
                        }
                        onClose={() => setSelected(undefined)}
                    />
                )
            )}
        </>
    );
}
