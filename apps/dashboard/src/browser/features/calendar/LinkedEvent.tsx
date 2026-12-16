import { EmptyState, Inspector, QueryStatus } from "@homelab/ui";
import { CalendarDays } from "lucide-react";

import { localDay } from "./calendarDays";
import { CalendarEditor } from "./CalendarEditor";
import { useCalendarEvent } from "./calendarQueries";

/** Resolve the event before opening its editor, including a link that has expired.
 * @param props - Public event ID and return action.
 * @returns An existing event or explicit lookup status, never a creation form.
 */
export function LinkedEvent({
    id,
    onClose,
}: {
    readonly id: string;
    readonly onClose: () => void;
}) {
    const query = useCalendarEvent(id);
    const event = query.data;
    if (!event)
        return (
            <Inspector title="Calendar event" icon={CalendarDays} onClose={onClose}>
                <QueryStatus query={query} label="Opening event…" />
                {query.isSuccess && (
                    <EmptyState message="This event is no longer available." />
                )}
            </Inspector>
        );
    const day = event.allDay
        ? localDay(Date.parse(event.startsAt))
        : new Date(event.startsAt);
    return <CalendarEditor day={day} event={event} onClose={onClose} />;
}
