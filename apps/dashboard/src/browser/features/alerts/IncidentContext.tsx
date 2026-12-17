import type { Incident } from "@homelab/contracts/alerts";
import {
    DetailSection,
    EventTimeline,
    formatDateTime,
    OpenArrow,
    queryRefresh,
    QueryStatus,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { History, Radio, Repeat2, ScrollText } from "lucide-react";
import type { ComponentProps } from "react";
import * as v from "valibot";

import { api } from "../../api/client";
import { useDetailLink } from "../../layout/detailLink";
import { useInfrastructure } from "../infrastructure/useInfrastructure";
import { logLocation } from "../logs/logLocation";
import { inventorySearch } from "../operations/inventoryLocation";
import { resourceLabel } from "../operations/resourceLabel";

const action =
    "arrow-link inline-block max-w-full rounded py-1 font-medium wrap-anywhere text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300";
type Entry = ComponentProps<typeof EventTimeline>["events"][number];

/** Distinguish explicit references to the selected episode from coincident work on its host.
 * @param props - Monitoring occurrence with a stable ID and original timestamps.
 * @returns Recorded transitions, related work and direct links to available observations. */
export function IncidentContext({ incident }: { readonly incident: Incident }) {
    const detail = useDetailLink();
    const { inventory } = useInfrastructure();
    const { id, host, service, startedAt, resolvedAt } = incident;
    const query = useQuery({
        queryKey: ["operations", "workspace", "incident", id],
        queryFn: ({ signal }) => api.workspace.incident.query({ id }, { signal }),
        ...queryRefresh("normal"),
        retry: false,
    });
    const related = query.data;
    const hosts = inventory?.hosts.filter(
        (item) => host && (item.host === host || item.name === host)
    );
    const apps = inventory?.applications.filter(
        (app) => host && app.host === host && app.name === service
    );
    const resource = hosts?.length === 1 ? hosts[0] : undefined;
    const app = apps?.length === 1 ? apps[0] : undefined;
    const logs = v.safeParse(logLocation, {
        ...(host ? { host } : {}),
        ...(service ? { service } : {}),
        range: "7d",
    });
    const events: Entry[] = [
        {
            id: "opening",
            time: startedAt,
            title: "Incident opened",
            detail: "Monitoring",
            tone: incident.severity === "error" ? "danger" : "warning",
        },
    ];
    if (resolvedAt)
        events.push({
            id: "resolution",
            time: resolvedAt,
            title: "Incident resolved",
            tone: "positive",
            detail: "Monitoring",
        });
    for (const window of related?.maintenance ?? []) {
        events.push({
            id: "maintenance-" + window.id,
            time: window.startsAt,
            title: (
                <Link className={action} {...detail({ kind: "event", id: window.id })}>
                    {window.title}
                    <OpenArrow />
                </Link>
            ),
            detail: `Maintenance until ${formatDateTime(window.endsAt)} · ${window.eligible ? "Matches deferral rule" : "Same scope"}`,
            tone: "info",
        });
        if (
            !resolvedAt &&
            Date.parse(window.endsAt) <= Date.parse(window.observedAt) &&
            incident.state === "active"
        )
            events.push({
                id: "end-" + window.id,
                time: window.endsAt,
                title: "Maintenance ended",
                detail: "Incident observed after the window",
                tone: "warning",
            });
    }
    for (const task of related?.tasks ?? []) {
        events.push({
            id: "task-" + task.number,
            time: task.at,
            tone: "info",
            title: (
                <Link className={action} {...detail({ kind: "task", id: task.number })}>
                    &#35;{task.number} · {task.title}
                    <OpenArrow />
                </Link>
            ),
            detail:
                "Task referring to this incident · " +
                resourceLabel(task.outcome.replaceAll("_", " ")),
        });
    }
    for (const kind of ["agent", "job"] as const) {
        for (const run of (kind === "agent" ? related?.agents : related?.jobs) ?? []) {
            const origin =
                kind === "agent"
                    ? "Agent work referring to this incident"
                    : "Same host · possible context";
            events.push({
                id: kind + run.id,
                time: run.at,
                tone: run.outcome === "failed" ? "danger" : "info",
                title: (
                    <Link className={action} {...detail({ kind, id: run.id })}>
                        {run.title}
                        <OpenArrow />
                    </Link>
                ),
                detail: origin + " · " + resourceLabel(run.outcome.replaceAll("_", " ")),
            });
        }
    }
    events.sort((a, b) => Date.parse(a.time) - Date.parse(b.time));
    return (
        <>
            <DetailSection title="Timeline" icon={History} framed={false}>
                <EventTimeline events={events} />
                <QueryStatus query={query} label="Loading related work…" />
                <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
                    {(host || service) && logs.success && (
                        <Link
                            {...detail({ kind: "logs", filters: logs.output })}
                            className={action}
                        >
                            <ScrollText
                                aria-hidden="true"
                                size={15}
                                className="mr-1.5 inline"
                            />
                            Logs · last 7 days
                            <OpenArrow />
                        </Link>
                    )}
                    {resource && (
                        <Link
                            {...detail({
                                kind: "inventory",
                                section: "hosts",
                                search: inventorySearch("hosts", resource.id),
                            })}
                            className={action}
                        >
                            <Radio
                                aria-hidden="true"
                                size={15}
                                className="mr-1.5 inline"
                            />
                            {resourceLabel(host)} metrics
                            <OpenArrow />
                        </Link>
                    )}
                    {app && (
                        <Link
                            {...detail({
                                kind: "inventory",
                                section: "applications",
                                search: inventorySearch("applications", app.id),
                            })}
                            className={action}
                        >
                            {resourceLabel(service)} metrics
                            <OpenArrow />
                        </Link>
                    )}
                </div>
            </DetailSection>
            {related && related.earlier.length > 0 && (
                <DetailSection icon={Repeat2} title="Earlier occurrences" framed={false}>
                    <EventTimeline
                        events={related.earlier.map((entry) => ({
                            id: entry.id,
                            time: entry.at,
                            tone: entry.outcome === "resolved" ? "positive" : "warning",
                            title: (
                                <Link
                                    className={action}
                                    {...detail({ kind: "incident", id: entry.id })}
                                >
                                    Inspect occurrence
                                    <OpenArrow />
                                </Link>
                            ),
                            detail: resourceLabel(entry.outcome),
                        }))}
                    />
                </DetailSection>
            )}
        </>
    );
}
