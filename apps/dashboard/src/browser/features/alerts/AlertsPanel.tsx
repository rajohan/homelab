import type { TableSort } from "@homelab/contracts/tableSort";
import {
    EmptyState,
    InventoryToolbar,
    listContinuation,
    LoadingState,
    OpenArrow,
    QueryStatus,
    ScrollList,
    SortControl,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { useSearch } from "@tanstack/react-router";
import { BellOff, BellRing, CheckCheck, History, Radio } from "lucide-react";
import { useDeferredValue, useState } from "react";
import * as v from "valibot";

import { ObservationBadge } from "../operations/ObservationBadge";
import { useExpired } from "../operations/useExpired";
import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { IncidentActivity } from "./IncidentActivity";
import { incidentLocation } from "./incidentLocation";
import { incidentOptions } from "./incidentQueries";
import { IncidentRow } from "./IncidentRow";

const scopes = [
    ["active", "Active", Radio],
    ["suppressed", "Suppressed", BellOff],
] as const;

/** Browse retained incidents without mixing a filtered page with global monitoring counts.
 * @param props - The active monitoring feed or its independent resolution history.
 * @returns A searchable, server-sorted stream with links to stable occurrence IDs.
 */
export function AlertsPanel({ state }: { readonly state: "current" | "resolved" }) {
    const live = state === "current";
    const { incident } = v.parse(incidentLocation, useSearch({ from: "/alerts" }));
    const [search, setSearch] = useState("");
    const [scope, setScope] = useState<"active" | "suppressed">();
    const [sort, setSort] = useState<TableSort>({
        id: live ? "priority" : "time",
        direction: "descending",
    });
    const order = {
        sort,
        onChange: setSort,
        options: [
            { value: "time", label: live ? "Started at" : "Resolved at" },
            { value: "name", label: "Incident" },
            { value: "host", label: "Host / service" },
            ...(live
                ? [
                      { value: "state", label: "Status" },
                      { value: "priority", label: "Priority" },
                  ]
                : []),
        ],
    };
    const needle = useDeferredValue(search.trim());
    const query = useInfiniteQuery(incidentOptions(state, sort, needle, scope));
    const data = query.data?.pages[0];
    const rows = query.data?.pages.flatMap((page) => page.incidents) ?? [];
    const expired = useExpired(
        Math.min(Date.parse(data?.capturedAt ?? ""), query.dataUpdatedAt || Infinity) +
            180_000
    );
    const unavailable =
        query.isError ||
        expired ||
        !data?.capturedAt ||
        query.data?.pages.some((page) => !page.configured || page.stale) === true;
    const count = (value: string) =>
        data?.counts.find((item) => item.state === value)?.count ?? 0;
    const resolved = data?.capturedAt ? count("resolved") : "—";
    let empty = live
        ? "No current incidents."
        : "No resolved incidents in retained history.";
    if (needle || scope) empty = "No matching incidents.";
    if (live && unavailable) empty = "Current incident status is unavailable.";
    if (live && !data?.capturedAt)
        empty = "Waiting for the first monitoring observation.";
    if (live && data?.configured === false)
        empty = "Incident collection is not configured.";
    return (
        <div className="incident-workspace">
            {live && (
                <div className="incident-overview">
                    <div className="incident-counts">
                        {scopes.map(([key, label, Icon]) => (
                            <button
                                key={key}
                                type="button"
                                onClick={() => setScope(scope === key ? undefined : key)}
                                aria-pressed={scope === key}
                                disabled={
                                    scope !== key && (unavailable || count(key) === 0)
                                }
                            >
                                <span>
                                    <Icon aria-hidden="true" size={15} />
                                    {label}
                                </span>
                                <strong
                                    className={
                                        key === "active" && !unavailable && count(key) > 0
                                            ? "text-amber-300"
                                            : undefined
                                    }
                                >
                                    {unavailable ? "—" : count(key)}
                                </strong>
                            </button>
                        ))}
                        <a
                            href="#resolved"
                            aria-label={
                                "Resolved incidents in retained history: " + resolved
                            }
                        >
                            <span>
                                <CheckCheck aria-hidden="true" size={15} />
                                Resolved
                            </span>
                            <strong>{resolved}</strong>
                            <OpenArrow />
                        </a>
                    </div>
                    {data?.activity?.length && !unavailable ? (
                        <IncidentActivity hours={data.activity} />
                    ) : null}
                </div>
            )}
            <InventoryToolbar
                icon={live ? BellRing : History}
                title={
                    live
                        ? (scopes.find(([key]) => key === scope)?.[1] ?? "Current")
                        : "Resolved"
                }
                badge={
                    live ? (
                        data && (
                            <ObservationBadge
                                configured={data.configured}
                                available={Boolean(data.capturedAt)}
                                stale={unavailable}
                            />
                        )
                    ) : (
                        <span className="text-xs text-primary-400 tabular-nums">
                            {resolved}
                        </span>
                    )
                }
                search={
                    <ViewSearch
                        views={{
                            section: live ? "incidents" : "resolved",
                            order,
                            ...(live
                                ? {
                                      choices: {
                                          status: choice(
                                              scope,
                                              [undefined, ...scopes.map(([key]) => key)],
                                              setScope
                                          ),
                                      },
                                  }
                                : {}),
                        }}
                        label={
                            live
                                ? "Search current incidents"
                                : "Search resolved incidents"
                        }
                        value={search}
                        onChange={setSearch}
                        maxLength={120}
                        placeholder="Find an incident…"
                    />
                }
                order={
                    <SortControl
                        label={live ? "current incidents" : "resolution history"}
                        {...order}
                    />
                }
            />
            {rows.length > 0 ? (
                <ScrollList
                    label={live ? "Current events" : "Resolved events"}
                    rows={rows}
                    framed
                    className="rounded-none border-0 bg-transparent"
                    getKey={(row) => row.id}
                    triggerPrefix="incident"
                    continuation={listContinuation(query, "Loading more incidents…")}
                    renderItem={(row) => (
                        <IncidentRow
                            row={row}
                            selected={row.id === incident}
                            unavailable={unavailable}
                        />
                    )}
                />
            ) : (
                <div className="p-4 sm:p-5">
                    <QueryStatus query={query} label="Loading incidents…" />
                    {query.isPlaceholderData && (
                        <LoadingState label="Updating incidents…" />
                    )}
                    {query.isSuccess && !query.isPlaceholderData && (
                        <EmptyState icon={live ? BellRing : History} message={empty} />
                    )}
                </div>
            )}
        </div>
    );
}
