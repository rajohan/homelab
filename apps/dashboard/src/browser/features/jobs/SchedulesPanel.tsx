import { describeSchedule, type ScheduleSummary } from "@homelab/contracts/operations";
import {
    Badge,
    DataTable,
    EmptyState,
    ErrorNotice,
    formatDateTime,
    isCancellation,
    LoadingState,
    queryRefresh,
    SectionPanel,
    Toast,
    type ToastMessage,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { CalendarClock } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { ScheduleActions } from "./ScheduleActions";
import { ScheduleHistory } from "./ScheduleHistory";

/**
 * List registered jobs with scheduling intent, manual actions and a per-job inspector.
 * @returns A live schedule inventory; disabled schedules are neutral, not failures.
 */
export function SchedulesPanel() {
    const [toast, setToast] = useState<ToastMessage>();
    const [selected, setSelected] = useState<ScheduleSummary>();
    const query = useQuery({
        queryKey: ["operations", "schedules"],
        queryFn: ({ signal }) => api.schedules.list.query(undefined, { signal }),
        ...queryRefresh("fast"),
        retry: false,
    });
    return (
        <>
            <SectionPanel tableSort icon={CalendarClock} title="Schedules">
                {query.isPending && <LoadingState label="Loading schedules…" />}
                {query.isError && <ErrorNotice error={query.error} />}
                {query.isSuccess && query.data.length === 0 && (
                    <EmptyState message="No job schedules registered." />
                )}
                {query.data && query.data.length > 0 && (
                    <DataTable
                        label="Job schedules"
                        compact
                        rowAction={{
                            label: (row) => `Open history for ${row.label}`,
                            onSelect: setSelected,
                        }}
                        rows={query.data}
                        getKey={(row) => row.id}
                        columns={[
                            {
                                id: "job",
                                sortValue: (row) => row.label,
                                label: "Job",
                                mobile: "title",
                                render: (row) => row.label,
                            },
                            {
                                id: "state",
                                sortValue: (row) => row.enabled,
                                label: "Status",
                                render: (row) => (
                                    <Badge tone={row.enabled ? "positive" : "neutral"}>
                                        {row.enabled ? "Enabled" : "Disabled"}
                                    </Badge>
                                ),
                            },
                            {
                                id: "size",
                                sortValue: (row) => row.resourceClass,
                                label: "Work size",
                                render: (row) => row.resourceClass,
                            },
                            {
                                id: "schedule",
                                sortValue: (row) => describeSchedule(row.schedule),
                                label: "Schedule",
                                render: (row) => describeSchedule(row.schedule),
                            },
                            {
                                id: "next",
                                sortValue: (row) => row.nextRunAt,
                                label: "Next run",
                                render: (row) => {
                                    if (row.enabled) return formatDateTime(row.nextRunAt);
                                    return row.disabledUntil
                                        ? `Resumes ${formatDateTime(row.disabledUntil)}`
                                        : "Disabled indefinitely";
                                },
                            },
                            {
                                id: "reason",
                                sortValue: (row) => row.disableReason,
                                label: "Disable reason",
                                mobile: "wide",
                                render: (row) => row.disableReason ?? "—",
                            },
                            {
                                id: "actions",
                                label: "Actions",
                                mobile: "actions",
                                render: (row) => (
                                    <ScheduleActions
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
                                ),
                            },
                        ]}
                    />
                )}
            </SectionPanel>
            <Toast toast={toast} onDismiss={() => setToast(undefined)} />
            {selected && (
                <ScheduleHistory
                    schedule={selected}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </>
    );
}
