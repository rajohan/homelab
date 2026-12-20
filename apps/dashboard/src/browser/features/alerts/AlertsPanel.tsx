import type { TableSort } from "@homelab/contracts/tableSort";
import { InventoryToolbar, OpenArrow, SortControl } from "@homelab/ui";
import { useSearch } from "@tanstack/react-router";
import { BellOff, BellRing, CheckCheck, History, Radio } from "lucide-react";
import { useDeferredValue, useState } from "react";
import * as v from "valibot";

import { ObservationBadge } from "../operations/ObservationBadge";
import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { IncidentActivity } from "./IncidentActivity";
import { IncidentList } from "./IncidentList";
import { incidentLocation } from "./incidentLocation";
import { useIncidentFeed } from "./incidentQueries";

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
    const feed = useIncidentFeed(state, sort, needle, scope);
    const { data, unavailable } = feed;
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
                    <IncidentActivity hours={unavailable ? undefined : data?.activity} />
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
            <IncidentList feed={feed} live={live} empty={empty} incident={incident} />
        </div>
    );
}
