import {
    EmptyState,
    listContinuation,
    LoadingState,
    QueryStatus,
    ScrollList,
} from "@homelab/ui";
import { BellRing, History } from "lucide-react";

import type { useIncidentFeed } from "./incidentQueries";
import { IncidentRow } from "./IncidentRow";

/** Keep current, historical and hourly results on the same virtual list.
 * @param props - The server feed, its accessible label and optional route selection.
 * @returns Paged rows or a padded loading, error or empty state.
 */
export function IncidentList({
    feed,
    live = false,
    empty,
    incident,
}: {
    readonly feed: ReturnType<typeof useIncidentFeed>;
    readonly live?: boolean;
    readonly empty: string;
    readonly incident?: string | undefined;
}) {
    const { rows, query, unavailable, hour } = feed;
    const label = live ? "Current events" : "Resolved events";
    return rows.length > 0 ? (
        <ScrollList
            label={hour ? "Incidents in selected hour" : label}
            rows={rows}
            framed
            className={hour ? "" : "rounded-none border-0 bg-transparent"}
            getKey={(row) => row.id}
            {...(!hour && { triggerPrefix: "incident" })}
            continuation={listContinuation(query, "Loading more incidents…")}
            renderItem={(row) => (
                <IncidentRow
                    row={row}
                    transition={hour?.kind}
                    selected={row.id === incident}
                    unavailable={unavailable}
                />
            )}
        />
    ) : (
        <div className={hour ? undefined : "p-4 sm:p-5"}>
            <QueryStatus query={query} label="Loading incidents…" />
            {query.isPlaceholderData && <LoadingState label="Updating incidents…" />}
            {query.isSuccess && !query.isPlaceholderData && (
                <EmptyState icon={live ? BellRing : History} message={empty} />
            )}
        </div>
    );
}
