import type { SecurityOverview } from "@homelab/contracts/security";
import {
    Badge,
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
    Router,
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
import { routerReport, securityOverview } from "./securityQuery";
import { type RequestLoader, SecurityRequests } from "./SecurityRequests";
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
    router: ["UniFi", Router, "No incoming threats reported in the last 24 hours."],
} as const;

/** Follow what CrowdSec detects on the public apps and what Edge does about it.
 * @param props - Optional row prefix and request source for isolated previews.
 * @returns The mode with its controls, what is still to set up, the connection to external lists, hourly traffic, and searchable lists of detections, blocks, list hits, exemptions, changes and data coverage.
 */
export function SecurityPanel({
    triggerPrefix = "security",
    loadRequests,
}: {
    readonly triggerPrefix?: string;
    readonly loadRequests?: RequestLoader;
}) {
    const triggerId = (key: string) => triggerPrefix + "-" + key;
    const [search, setSearch] = useState("");
    const [requested, setList] = useState<SecurityView>("detections");
    const [selection, select] = useInspectorSelection<string>();
    const [opened, setOpened] = useState<{ hour: number; refused: boolean } | null>(null);
    const expiredHour = useExpired((opened?.hour ?? 0) + 86_400_000);
    const requestHour = expiredHour ? null : (opened?.hour ?? null);
    const refusedOnly = requestHour !== null && !!opened?.refused;
    function showRequests(next: number | null, refused = false) {
        select(undefined);
        setOpened(next === null ? null : { hour: next, refused });
    }
    function setView(next: SecurityView) {
        showRequests(null);
        setList(next);
    }
    const query = useQuery(securityOverview);
    const router = useQuery(routerReport);
    const report = router.data;
    const data = query.data;
    const status = data?.status;
    const view = status ? requested : "router";
    const network = view === "router";
    const receiverExpired = useExpired(Date.parse(report?.receiverAt ?? "") + 720_000);
    const receiverStale = router.isError || receiverExpired;
    const routerCount = report?.entries.length ?? 0;
    const indicator =
        !routerCount && (receiverStale || !report?.lastCef || report.incomplete)
            ? "—"
            : routerCount + (report?.truncated ? "+" : "");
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
    const all = securityRows(view, status, report);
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
    const edgeMissing = (!data || !status) && (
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
    if (edgeMissing && (!report?.receiverAt || query.isPending)) return edgeMissing;
    const blocking = status && status.actual !== "observe";
    const controls = !!data?.controls && !data.busy && !unavailable && !trialExpired;
    const title = (key: SecurityView) => {
        if (key === "candidates" && blocking) return "Blocked";
        // In Observe the only blocks on record are the ones Edge keeps to come back.
        if (key === "blocks" && status?.keptBlocks.length) return "Kept blocks";
        return lists[key][0];
    };
    const selected = ordered.find((row) => row.id === selection);
    const [, Icon, none] = lists[view];
    let empty = view === "candidates" && blocking ? "No blocks recorded." : none;
    if (network) {
        if (!report?.receiverAt) empty = "No receiver data from Monitor.";
        else if (receiverStale) empty = "No recent update from Monitor.";
        else if (report.incomplete) empty = "Some router records could not be read.";
        else if (!report.lastCef) empty = "Waiting for logs from UniFi.";
    }
    const stale = network ? receiverStale : unavailable || trialExpired;
    const checkedAt = network ? report?.receiverAt : status?.checkedAt;
    const showProgress = network && (router.isPending || router.isError);
    let badge = (
        <ObservationBadge
            configured={network || !!data?.configured}
            available={!network || !!report?.receiverAt}
            stale={stale}
        />
    );
    if (network && report?.incomplete && !stale)
        badge = <Badge tone="warning">Incomplete</Badge>;
    return (
        <div className="incident-workspace">
            {edgeMissing}
            {data && status && (
                <>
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
                                const count =
                                    key === "router"
                                        ? indicator
                                        : securityCount(status, key);
                                const warn =
                                    (key === "candidates" ||
                                        key === "blocks" ||
                                        key === "hits") &&
                                    count !== 0;
                                return (
                                    <button
                                        type="button"
                                        key={key}
                                        aria-pressed={
                                            requestHour === null && view === key
                                        }
                                        onClick={() => setView(key)}
                                    >
                                        <span>
                                            <TileIcon aria-hidden="true" size={15} />
                                            {title(key)}
                                        </span>
                                        <strong
                                            className={
                                                warn ? "text-amber-300" : undefined
                                            }
                                        >
                                            {count}
                                        </strong>
                                    </button>
                                );
                            })}
                        </fieldset>
                        <SecurityActivity
                            traffic={status.traffic}
                            selected={requestHour}
                            refusedOnly={refusedOnly}
                            onSelect={showRequests}
                        />
                    </div>
                </>
            )}
            {status && requestHour !== null ? (
                <SecurityRequests
                    key={requestHour + (refusedOnly ? "-refused" : "-all")}
                    hour={requestHour}
                    refusedOnly={refusedOnly}
                    triggerPrefix={triggerPrefix}
                    traffic={status.traffic}
                    load={loadRequests}
                    onClose={() => showRequests(null)}
                />
            ) : (
                <>
                    <InventoryToolbar
                        icon={Icon}
                        title={network ? "UniFi · 24h" : title(view)}
                        badge={!showProgress && badge}
                        order={<SortControl label="security records" {...control} />}
                        search={
                            <ViewSearch
                                views={{
                                    section: "security",
                                    order: control,
                                    choices: {
                                        list: choice(view, securityViews, setView),
                                    },
                                }}
                                label="Search security records"
                                placeholder="Search records…"
                                clearLabel="Clear security search"
                                value={search}
                                onChange={setSearch}
                            />
                        }
                    />
                    {showProgress && (
                        <div className="p-4 sm:p-5">
                            <QueryStatus
                                query={router}
                                label="Reading UniFi reports…"
                                source="UniFi"
                            />
                        </div>
                    )}
                    {rows.length > 0 ? (
                        <ScrollList
                            key={view}
                            triggerPrefix={triggerPrefix}
                            label={title(view)}
                            framed
                            className="rounded-none border-0 bg-transparent"
                            rows={ordered}
                            getKey={(row) => row.id}
                            renderItem={(row) => (
                                <SecurityLine
                                    triggerId={triggerId(row.id)}
                                    row={row}
                                    selected={row.id === selection}
                                    onOpen={() => select(row.id)}
                                />
                            )}
                        />
                    ) : (
                        !showProgress && (
                            <div className="p-4 sm:p-5">
                                <EmptyState
                                    icon={Icon}
                                    message={
                                        needle ? "No matching security records." : empty
                                    }
                                />
                            </div>
                        )
                    )}
                    {selected && checkedAt && (
                        <SecurityDetail
                            key={selected.id}
                            triggerId={triggerId(selected.id)}
                            row={selected}
                            checkedAt={checkedAt}
                            unavailable={stale}
                            controls={!network && controls}
                            onClose={() => select(undefined)}
                        />
                    )}
                </>
            )}
        </div>
    );
}
