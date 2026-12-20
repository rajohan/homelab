import type { CalendarEvent } from "@homelab/contracts/miraCalendar";
import {
    addDays,
    Button,
    EmptyState,
    InventoryToolbar,
    listContinuation,
    QueryStatus,
    ScrollList,
    useClock,
} from "@homelab/ui";
import { Plus, Wrench } from "lucide-react";

import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { CalendarEditor } from "./CalendarEditor";
import { useCalendarRange } from "./calendarQueries";
import { MaintenanceRow } from "./MaintenanceRow";

/** Review planned interruptions, active windows and recent outcomes on one timeline.
 * @returns The owner's calendar windows and the incidents observed during each one. */
export function MaintenanceWindows() {
    const today = useClock("day");
    const minute = useClock("minute").getTime();
    const query = useCalendarRange(addDays(today, -7), addDays(today, 85), true);
    const now = Math.max(minute, query.dataUpdatedAt);
    const [editing, edit] = useInspectorSelection<CalendarEvent | "new">();
    const rows = new Map(
        query.data?.pages.flatMap((page) =>
            page.items.map((item) => [item.id, item] as const)
        )
    );
    const incidents = query.data?.pages.flatMap((page) => page.incidents ?? []) ?? [];
    const stale = query.isError;
    const rank = (event: CalendarEvent) =>
        Date.parse(event.endsAt) <= now
            ? Number.MAX_SAFE_INTEGER
            : Date.parse(event.startsAt);
    const sorted = [...rows.values()].toSorted(
        (a, b) => rank(a) - rank(b) || Date.parse(b.endsAt) - Date.parse(a.endsAt)
    );
    return (
        <>
            <InventoryToolbar
                icon={Wrench}
                title="Maintenance"
                badge={
                    <span className="text-xs text-primary-400">
                        Past 7 days · Next 12 weeks
                    </span>
                }
                primary={
                    <Button
                        size="sm"
                        aria-label="Plan maintenance"
                        title="Plan maintenance"
                        icon={Plus}
                        onClick={() => edit("new")}
                        className="@max-[19rem]/inventory-tools:size-11 @max-[19rem]/inventory-tools:px-0"
                    >
                        <span className="@max-[19rem]/inventory-tools:hidden">
                            Plan
                            <span className="@max-[28rem]/inventory-tools:hidden">
                                {" "}
                                maintenance
                            </span>
                        </span>
                    </Button>
                }
            />
            <div className="space-y-3 p-4 empty:hidden sm:p-5">
                {!query.isFetchNextPageError && (
                    <QueryStatus
                        query={query}
                        label="Reading maintenance windows…"
                        source="Maintenance"
                    />
                )}
                {query.isSuccess && rows.size === 0 && (
                    <EmptyState icon={Wrench} title="No maintenance in this period." />
                )}
            </div>
            <ScrollList
                framed
                className="rounded-none border-0 bg-transparent"
                label="Maintenance windows"
                triggerPrefix="window"
                rows={sorted}
                getKey={(event) => event.id}
                continuation={listContinuation(query, "Reading more windows…", "next")}
                renderItem={(event) => (
                    <MaintenanceRow
                        event={event}
                        selected={editing !== "new" && editing?.id === event.id}
                        onEdit={() => edit(event)}
                        now={now}
                        stale={stale}
                        incidents={incidents.filter((item) => item.window === event.id)}
                    />
                )}
            />
            {editing && (
                <CalendarEditor
                    key={editing === "new" ? "new" : editing.id + ":" + editing.version}
                    maintenance
                    day={today}
                    event={editing === "new" ? undefined : editing}
                    onClose={() => edit(undefined)}
                />
            )}
        </>
    );
}
