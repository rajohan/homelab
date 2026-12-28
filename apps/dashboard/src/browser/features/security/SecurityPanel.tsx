import {
    EmptyState,
    InventoryToolbar,
    QueryStatus,
    ScrollList,
    SortControl,
    useInventorySort,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Ban, Eye, History, Shield, ShieldAlert, ShieldCheck, Siren } from "lucide-react";
import { useState } from "react";

import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { ObservationBadge } from "../operations/ObservationBadge";
import { useExpired } from "../operations/useExpired";
import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { SecurityActivity } from "./SecurityActivity";
import { SecurityDetail } from "./SecurityDetail";
import { SecurityLine } from "./SecurityLine";
import { SecurityMode } from "./SecurityMode";
import { securityOverview } from "./securityQuery";
import { securityRows, type SecurityView, securityViews } from "./securityRows";

const lists = {
    detections: ["Detections", ShieldAlert, "No detections in the last day."],
    candidates: ["Would block", Siren, "No client would be or is blocked."],
    blocks: ["Active blocks", Ban, "No address is blocked."],
    exemptions: ["Exemptions", ShieldCheck, "No address is exempt."],
    history: ["History", History, "No change has been recorded."],
    coverage: ["Coverage", Eye, "Edge reported no data sources."],
} as const;

/** Follow what CrowdSec detects on the public apps and what Edge does about it.
 * @returns The mode with its controls, hourly traffic, and searchable lists of detections, blocks, exemptions, changes and data coverage.
 */
export function SecurityPanel() {
    const [search, setSearch] = useState("");
    const [view, setView] = useState<SecurityView>("detections");
    const [selection, select] = useInspectorSelection<string>();
    const query = useQuery(securityOverview);
    const data = query.data;
    const status = data?.status;
    const expired = useExpired(
        Math.min(Date.parse(data?.capturedAt ?? ""), query.dataUpdatedAt) + 180_000
    );
    const unavailable =
        !data?.configured || query.isError || data.stale || expired || !status;
    const all = status ? securityRows(status, view) : [];
    const needle = search.trim().toLowerCase();
    const rows = all.filter((row) =>
        `${row.title} ${row.subtitle} ${row.state}`.toLowerCase().includes(needle)
    );
    const { ordered, control } = useInventorySort(rows, [
        {
            label: "Most recent",
            value: (row) => (row.when ? -Date.parse(row.when) : null),
        },
        { label: "Name", value: (row) => row.title },
        { label: "Status", value: (row) => row.state },
    ]);
    if (!data || !status)
        return (
            <div className="p-4 sm:p-5">
                <QueryStatus query={query} label="Loading Edge security…" />
                {query.isSuccess && (
                    <EmptyState
                        icon={Shield}
                        message={
                            data?.configured
                                ? "Waiting for the first security status from Edge."
                                : "Edge security is not set up. No worker reads it, so nothing is known and nothing is blocked by it."
                        }
                    />
                )}
            </div>
        );
    const blocking = status.actual !== "observe";
    const clients = new Set(status.detections.map((row) => row.client).filter(Boolean))
        .size;
    const covered = status.coverage.filter((row) => row.available).length;
    const amount = (key: SecurityView) =>
        key === "coverage"
            ? covered + "/" + status.coverage.length
            : securityRows(status, key).length;
    const title = (key: SecurityView) =>
        key === "candidates" && blocking ? "Blocked" : lists[key][0];
    const selected = ordered.find((row) => row.id === selection);
    const [, Icon, empty] = lists[view];
    return (
        <div className="incident-workspace">
            <SecurityMode overview={data} unavailable={unavailable} />
            <div className="incident-overview">
                <fieldset className="incident-counts" aria-label="Security lists">
                    {securityViews.map((key) => {
                        const TileIcon = lists[key][1];
                        const warn =
                            (key === "candidates" || key === "blocks") &&
                            amount(key) !== 0;
                        return (
                            <button
                                type="button"
                                key={key}
                                aria-pressed={view === key}
                                onClick={() => {
                                    select(undefined);
                                    setView(key);
                                }}
                            >
                                <span>
                                    <TileIcon aria-hidden="true" size={15} />
                                    {title(key)}
                                </span>
                                <strong className={warn ? "text-amber-300" : undefined}>
                                    {amount(key)}
                                </strong>
                            </button>
                        );
                    })}
                </fieldset>
                <SecurityActivity traffic={status.traffic} />
            </div>
            <InventoryToolbar
                icon={Icon}
                title={title(view)}
                badge={
                    <>
                        <ObservationBadge
                            configured={data.configured}
                            available
                            stale={unavailable}
                        />
                        {view === "detections" && (
                            <span className="text-xs text-primary-400 tabular-nums">
                                {status.detections.length} detections from {clients}{" "}
                                clients
                            </span>
                        )}
                    </>
                }
                order={<SortControl label="security records" {...control} />}
                search={
                    <ViewSearch
                        views={{
                            section: "security",
                            order: control,
                            choices: { list: choice(view, securityViews, setView) },
                        }}
                        label="Search security records"
                        placeholder="Address, name or rule…"
                        clearLabel="Clear security search"
                        value={search}
                        onChange={setSearch}
                    />
                }
            />
            {rows.length > 0 ? (
                <ScrollList
                    label={title(view)}
                    framed
                    className="rounded-none border-0 bg-transparent"
                    rows={ordered}
                    getKey={(row) => row.id}
                    renderItem={(row) => (
                        <SecurityLine
                            row={row}
                            selected={row.id === selection}
                            onOpen={() => select(row.id)}
                        />
                    )}
                />
            ) : (
                <div className="p-4 sm:p-5">
                    <EmptyState
                        icon={Icon}
                        message={needle ? "No matching security records." : empty}
                    />
                </div>
            )}
            {selected && (
                <SecurityDetail
                    key={selected.id}
                    row={selected}
                    controls={data.controls && !data.busy && !unavailable}
                    onClose={() => select(undefined)}
                />
            )}
        </div>
    );
}
