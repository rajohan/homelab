import { addDays, Inspector } from "@homelab/ui";
import { CalendarDays } from "lucide-react";
import { useState } from "react";

import { DetailPanel } from "../../layout/DetailPanel";
import { CalendarAgenda } from "./CalendarAgenda";
import { calendarDays } from "./calendarDays";
import { useCalendarRange } from "./calendarQueries";

/** Display the full local day from a date reference, including overnight and all-day entries.
 * @param props - Linked ISO date and return to the original text.
 * @returns A paginated agenda with nested event details.
 */
export function LinkedDay({
    date,
    onClose,
}: {
    readonly date: string;
    readonly onClose: () => void;
}) {
    const day = new Date(date + "T00:00:00");
    const end = addDays(day, 1);
    end.setHours(0, 0, 0, 0);
    const query = useCalendarRange(day, end);
    const events = calendarDays(
        query.data?.pages.flatMap((page) => page.items) ?? [],
        day,
        1
    )(day);
    const [selected, select] = useState<string>();
    return (
        <Inspector title="Calendar" icon={CalendarDays} onClose={onClose}>
            <CalendarAgenda
                day={day}
                events={events}
                onSelect={(item) => select(item.id)}
                query={query}
            />
            {selected && (
                <DetailPanel
                    key={selected}
                    initial={{ kind: "event", id: selected }}
                    onClose={() => select(undefined)}
                />
            )}
        </Inspector>
    );
}
