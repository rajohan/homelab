import {
    Badge,
    EmptyState,
    FeedRow,
    InventoryToolbar,
    queryRefresh,
    QueryStatus,
    ScrollList,
    Timestamp,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { BellRing, Repeat2 } from "lucide-react";

import { api } from "../../api/client";
import { useDetailLink } from "../../layout/detailLink";
import { resourceLabel } from "../operations/resourceLabel";
import { AskMira } from "../operator/AskMira";
import { incidentTitle } from "./incidentTitle";

/** Group actual episodes by rule, host and service instead of counting duplicate readings.
 * @returns The most frequently repeated incidents, with context for investigating a lasting fix. */
export function RecurringIncidents() {
    const detail = useDetailLink();
    const query = useQuery({
        queryKey: ["operations", "alerts", "recurring"],
        queryFn: ({ signal }) => api.workspace.recurring.query({}, { signal }),
        ...queryRefresh("normal"),
        retry: false,
    });
    const rows = query.data ?? [];
    return (
        <>
            <InventoryToolbar
                title="Repeated incidents"
                icon={Repeat2}
                badge={<Badge>30 days</Badge>}
            />
            <div className="p-4 empty:hidden sm:p-5">
                <QueryStatus query={query} label="Checking previous occurrences…" />
                {query.isSuccess && rows.length === 0 && (
                    <EmptyState message="No repeated incidents in the last 30 days of recorded history." />
                )}
            </div>
            {rows.length > 0 && (
                <ScrollList
                    label="Most frequent incidents"
                    rows={rows}
                    getKey={(row) => row.id}
                    framed
                    className="rounded-none border-0 bg-transparent"
                    renderItem={(row) => {
                        const scope = [
                            resourceLabel(row.host),
                            resourceLabel(row.service),
                        ]
                            .filter(Boolean)
                            .join(" · ");
                        return (
                            <FeedRow
                                icon={
                                    <BellRing
                                        aria-hidden="true"
                                        className="text-amber-300"
                                        size={18}
                                    />
                                }
                                render={(props) => (
                                    <Link
                                        {...props}
                                        className={`${props.className} ps-4 sm:ps-5`}
                                        {...detail({ kind: "incident", id: row.id })}
                                    />
                                )}
                                status={
                                    <Badge tone="warning">{row.occurrences} times</Badge>
                                }
                                detail={
                                    <span className="text-xs leading-5 text-primary-400">
                                        <span className="block">
                                            {scope || "No host or service reported"}
                                        </span>
                                        Latest <Timestamp value={row.latest} />
                                    </span>
                                }
                                accessory={
                                    <AskMira
                                        subject={{
                                            kind: "recurring incident",
                                            id: row.id,
                                            name: row.name,
                                            host: row.host,
                                            service: row.service,
                                            at: row.latest,
                                            range:
                                                row.occurrences +
                                                " occurrences since " +
                                                row.first,
                                            status: row.state,
                                        }}
                                    />
                                }
                            >
                                <strong>{incidentTitle(row.name)}</strong>
                            </FeedRow>
                        );
                    }}
                />
            )}
        </>
    );
}
