import type { SecurityOverview } from "@homelab/contracts/security";
import {
    EmptyState,
    InventoryToolbar,
    QueryStatus,
    ScrollList,
    SortControl,
    useInventorySort,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import {
    Ban,
    Eye,
    History,
    ListChecks,
    ListX,
    Shield,
    ShieldAlert,
    ShieldCheck,
    Siren,
} from "lucide-react";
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
import {
    securityCount,
    securityRows,
    type SecurityView,
    securityViews,
} from "./securityRows";
import { SecuritySetup } from "./SecuritySetup";

/** Say why no security status is shown yet.
 * @param data - The overview, once it loaded.
 * @returns What is missing, and who provides it.
 */
function waiting(data: SecurityOverview | undefined) {
    if (!data?.configured)
        return {
            title: "Security status unknown",
            description: "No worker is connected to Edge.",
        };
    if (data.setupHint)
        return { title: "Set up Edge security", description: data.setupHint };
    if (data.answered === false || data.capturedAt)
        return {
            title: "Security status unknown",
            description: "Check the worker connection and Edge configuration.",
        };
    return {
        title: "Waiting for Edge",
        description: "The first check runs within a minute.",
    };
}

const lists = {
    detections: ["Detections", ShieldAlert, "No detections recorded."],
    candidates: ["Would block", Siren, "No potential blocks recorded."],
    blocks: ["Local blocks", Ban, "No address is blocked by a detection on Edge."],
    hits: ["List hits", ListX, "No list hits recorded."],
    exemptions: ["Exemptions", ShieldCheck, "No address is exempt."],
    lists: ["Blocklists", ListChecks, "No active list entries on Edge."],
    history: ["History", History, "No change has been recorded."],
    coverage: ["Coverage", Eye, "Edge reported no data sources."],
} as const;

/** Follow what CrowdSec detects on the public apps and what Edge does about it.
 * @returns The mode with its controls, what is still to set up, the connection to external lists, hourly traffic, and searchable lists of detections, blocks, list hits, exemptions, changes and data coverage.
 */
export function SecurityPanel() {
    const [search, setSearch] = useState("");
    const [view, setList] = useState<SecurityView>("detections");
    const [selection, select] = useInspectorSelection<string>();
    function setView(next: SecurityView) {
        select(undefined);
        setList(next);
    }
    const query = useQuery(securityOverview);
    const data = query.data;
    const status = data?.status;
    const expired = useExpired(
        Math.min(Date.parse(data?.capturedAt ?? ""), query.dataUpdatedAt) + 180_000
    );
    const deadlinePassed = useExpired(Date.parse(status?.terms?.deadline ?? ""));
    const trialExpired = status?.actual === "trial" && deadlinePassed;
    const unavailable =
        !data?.configured ||
        query.isError ||
        data.answered === false ||
        data.stale ||
        expired ||
        !status;
    const all = status ? securityRows(status, view) : [];
    const needle = search.trim().toLowerCase();
    const rows = all.filter(
        (row) =>
            `${row.title} ${row.subtitle} ${row.state}`.toLowerCase().includes(needle) ||
            row.facts.some(
                (fact) =>
                    fact.countryCode &&
                    (fact.countryCode.toLowerCase() === needle ||
                        fact.value.toLowerCase().includes(needle))
            )
    );
    const expiring = view === "blocks" || view === "exemptions";
    const { ordered, control } = useInventorySort(rows, [
        {
            label: expiring ? "Expiry" : "Most recent",
            value: (row) =>
                row.when ? (expiring ? 1 : -1) * Date.parse(row.when) : null,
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
                        {...waiting(data)}
                        action={
                            (data?.setupHint ||
                                data?.answered === false ||
                                data?.capturedAt) && (
                                <Link
                                    className="record-link font-medium"
                                    to="/updates"
                                    hash="configuration"
                                >
                                    Open configuration
                                </Link>
                            )
                        }
                    />
                )}
            </div>
        );
    const blocking = status.actual !== "observe";
    const controls = data.controls && !data.busy && !unavailable && !trialExpired;
    const title = (key: SecurityView) => {
        if (key === "candidates" && blocking) return "Blocked";
        // In Observe the only blocks on record are the ones Edge keeps to come back.
        if (key === "blocks" && status.keptBlocks.length > 0) return "Kept blocks";
        return lists[key][0];
    };
    const selected = ordered.find((row) => row.id === selection);
    const [, Icon, none] = lists[view];
    const empty = view === "candidates" && blocking ? "No blocks recorded." : none;
    return (
        <div className="incident-workspace">
            <SecurityMode
                overview={data}
                unavailable={unavailable}
                trialExpired={trialExpired}
                controls={controls}
            />
            {!status.setup.complete && (
                <SecuritySetup setup={status.setup} controls={controls} />
            )}

            <div className="incident-overview security-overview">
                <fieldset
                    className="incident-counts security-counts"
                    aria-label="Security lists"
                >
                    {securityViews.map((key) => {
                        const TileIcon = lists[key][1];
                        const count = securityCount(status, key);
                        const warn =
                            (key === "candidates" ||
                                key === "blocks" ||
                                key === "hits") &&
                            count !== 0;
                        return (
                            <button
                                type="button"
                                key={key}
                                aria-pressed={view === key}
                                onClick={() => setView(key)}
                            >
                                <span>
                                    <TileIcon aria-hidden="true" size={15} />
                                    {title(key)}
                                </span>
                                <strong className={warn ? "text-amber-300" : undefined}>
                                    {count}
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
                    <ObservationBadge
                        configured={data.configured}
                        available
                        stale={unavailable || trialExpired}
                    />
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
                        placeholder="Search records…"
                        clearLabel="Clear security search"
                        value={search}
                        onChange={setSearch}
                    />
                }
            />
            {rows.length > 0 ? (
                <ScrollList
                    key={view}
                    triggerPrefix="security"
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
                    checkedAt={status.checkedAt}
                    unavailable={unavailable || trialExpired}
                    controls={controls}
                    onClose={() => select(undefined)}
                />
            )}
        </div>
    );
}
