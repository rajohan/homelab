import type {
    EdgeRequest,
    RouterReport,
    SecurityStatus,
} from "@homelab/contracts/security";
import { formatMetric } from "@homelab/ui";
import {
    Ban,
    Eye,
    EyeOff,
    Globe,
    History,
    ListChecks,
    ListX,
    type LucideIcon,
    Router,
    ShieldAlert,
    ShieldCheck,
    ShieldQuestion,
} from "lucide-react";

import { formatJobActor } from "../jobs/jobPresentation";

export const modeLabels = {
    observe: "Observe",
    trial: "Blocking trial",
    block: "Blocking",
} as const;

export const modeTones = {
    observe: "neutral",
    trial: "warning",
    block: "danger",
} as const;

/** Identify the last reported connection independently of the age of this observation.
 * @param central - Local registration and the last Central API check.
 * @returns The connection label and the tone shared by the overview and inspector.
 */
export function listConnection(
    central: SecurityStatus["central"]
): readonly [string, Tone] {
    if (!central.registered) return ["Local only", "neutral"];
    if (!central.connected || central.reached === false) return ["Offline", "warning"];
    return central.reached ? ["Connected", "positive"] : ["Unknown", "neutral"];
}

/** Resolve the names actually selected, even when a subscription has disappeared.
 * @param status - The Edge observation containing current list names.
 * @param keys - Keys saved with the current or confirmed policy.
 * @returns Names or the original key when the source is no longer available.
 */
export function listNames(status: SecurityStatus, keys: readonly string[]) {
    return (
        keys
            .map(
                (key) =>
                    status.central.sources.find((source) => source.key === key)?.name ??
                    key
            )
            .join(", ") || "None"
    );
}

export const securityViews = [
    "detections",
    "candidates",
    "blocks",
    "hits",
    "exemptions",
    "lists",
    "history",
    "coverage",
    "router",
] as const;
export type SecurityView = (typeof securityViews)[number];
type EdgeView = Exclude<SecurityView, "router">;

type Tone = "neutral" | "info" | "positive" | "warning" | "danger";
type Detection = SecurityStatus["detections"][number];

/** A value shown in the detail panel. A timestamp is rendered in the operator's time zone. */
export interface SecurityFact {
    readonly label: string;
    readonly value: string;
    readonly time?: boolean;
    readonly address?: boolean;
    readonly detail?: string;
    readonly countryCode?: string;
}

const regions = new Intl.DisplayNames(["en"], { type: "region", fallback: "none" });

function countryFact(code?: string | null): SecurityFact[] {
    if (!code || !/^[A-Z]{2}$/.test(code) || code === "ZZ") return [];
    const name = regions.of(code);
    return name ? [{ label: "IP country", value: name, countryCode: code }] : [];
}

/** One line in any of the security lists, with everything its detail panel shows. */
export interface SecurityRow {
    readonly id: string;
    readonly router?: boolean;
    readonly request?: boolean;
    readonly icon: LucideIcon;
    readonly color: string;
    readonly title: string;
    readonly subtitle: string;
    readonly whenLabel: string;
    readonly when: string | null;
    /** What stands in place of a time that does not exist, such as no expiry. */
    readonly whenText?: string;
    readonly measure: string;
    readonly tone: Tone;
    readonly state: string;
    readonly heading: string;
    readonly facts: readonly SecurityFact[];
    /** Detection threshold and scope, available on demand in the inspector. */
    readonly rule?: string;
    /** The current record, which can differ from the detection being inspected. */
    readonly target?: {
        readonly client: string;
        readonly action: "unblock" | "drop" | "exempt" | "unexempt";
        readonly source: string;
        readonly since: string;
        readonly until?: string | null;
    };
}

const colors = {
    danger: "text-rose-400",
    warning: "text-amber-300",
    info: "text-accent-300",
    neutral: "text-primary-400",
    positive: "text-emerald-400",
} as const;

function responseTone(status: number): Tone {
    if (status === 499) return "neutral";
    if (status >= 500) return "danger";
    if (status >= 400) return "warning";
    return status >= 200 && status < 300 ? "positive" : "neutral";
}

function elapsed(us: number | null) {
    if (us === null) return "";
    if (us < 1000) return (us || "<1") + " µs";
    if (us < 1_000_000) return formatMetric(us / 1000) + " ms";
    return formatMetric(us / 1_000_000, "seconds");
}

/** Describe a completed request. Only an explicit refusal route identifies an Edge block.
 * @param row - One bounded, public access log entry.
 * @returns The shared list and detail presentation with no address management actions.
 */
export function requestRow(row: EdgeRequest): SecurityRow {
    const tone = responseTone(row.status);
    const duration = elapsed(row.durationUs);
    const client = row.client ?? "Unknown client";
    const host = row.host ?? "Unknown host";
    const country = countryFact(row.country);
    const location = row.local ? "Local" : country[0]?.countryCode;
    const refused = row.refused === "list" ? "Blocklist" : "Local block";
    return {
        id: row.id,
        request: true,
        icon: Globe,
        color: colors[tone],
        title: row.method + " " + host,
        subtitle: [client, location].filter(Boolean).join(" · "),
        whenLabel: "Started",
        when: row.at,
        measure: duration,
        tone,
        state: String(row.status),
        heading: "Edge request",
        facts: [
            { label: "Started", value: row.at, time: true },
            { label: "Client IP", value: client, address: true },
            ...(row.local ? [{ label: "Network", value: "Local" }] : country),
            { label: "Host", value: host },
            { label: "Method", value: row.method },
            {
                label: "HTTP status",
                value:
                    row.status === 499
                        ? "499 · Client closed the connection"
                        : String(row.status),
            },
            ...(row.refused ? [{ label: "Refused by", value: refused }] : []),
            { label: "Duration", value: duration || "Not reported" },
            { label: "Response size", value: formatMetric(row.bytes, "bytes") },
        ],
    };
}

const outcomes: Readonly<Record<Detection["outcome"], readonly [Tone, string, string]>> =
    {
        "would-block": [
            "warning",
            "Would block",
            "Recorded in Observe. No block applied.",
        ],
        blocked: ["danger", "Blocked", "A local block started."],
        "already-blocked": [
            "danger",
            "Already blocked",
            "The block predated this detection.",
        ],
        shielded: ["neutral", "Protected", "This address is protected."],
        exempt: ["info", "Exempt", "An exemption prevented this block."],
        "unknown-client": ["neutral", "Unknown", "No individual client identified."],
        "outside-scope": [
            "neutral",
            "Out of scope",
            "Outside the confirmed blocking scope.",
        ],
        "before-block": ["neutral", "Earlier", "The detection predates blocking."],
        unverified: ["neutral", "Unverified", "Protected addresses were unknown."],
        full: ["warning", "List full", "The local block limit was reached."],
        "no-single-address": [
            "warning",
            "No block",
            "No single address met the threshold.",
        ],
        "report-only": ["info", "Report only", "This rule never blocks an address."],
    };

function candidate(row: Detection, mode: SecurityStatus["actual"]) {
    return mode === "observe"
        ? row.outcome === "would-block"
        : row.outcome === "blocked" || row.outcome === "already-blocked";
}

/** Count the records without building inspector details for all eight lists.
 * @param status - One Edge observation.
 * @param view - The tile to count.
 * @returns A record count or a fraction of observed data sources.
 */
export function securityCount(status: SecurityStatus, view: EdgeView) {
    switch (view) {
        case "coverage": {
            return (
                status.coverage.filter((row) => row.available).length +
                "/" +
                status.coverage.length
            );
        }
        case "blocks": {
            return status.blocks.length + status.keptBlocks.length;
        }
        case "lists": {
            return status.central.sources.length;
        }
        case "candidates": {
            return status.detections.filter((row) => candidate(row, status.actual))
                .length;
        }
        default: {
            return status[view].length;
        }
    }
}

function requests(count: number, partial = false) {
    if (partial) return count.toLocaleString("en") + "+ requests";
    return count === 1 ? "1 request" : count.toLocaleString("en") + " requests";
}

function countedFacts(
    counted: Detection["counted"],
    client: string | null
): readonly SecurityFact[] {
    if (!counted) return [];
    return [
        { label: "IPv6 network", value: counted.network },
        { label: "Addresses", value: String(counted.addresses) },
        { label: "Retained requests", value: String(counted.kept) },
        ...(client ? [{ label: "From this IP", value: String(counted.sent) }] : []),
    ];
}

const shields: Readonly<Record<NonNullable<Detection["shield"]>, string>> = {
    internal: "An internal or private address, such as the Mesh gateway.",
    intermediary: "A trusted proxy. Blocking it would block everyone behind it.",
    own: "One of the homelab's own public addresses.",
    unroutable: "Not the address of one client.",
};

const actions: Readonly<Partial<Record<string, string>>> = {
    activate: "Blocking trial started",
    confirm: "Blocking confirmed",
    observe: "Return to Observe requested",
    "return-to-observe": "Returned to Observe",
    "emergency-stop": "Emergency stop from the Edge console",
    block: "Client blocked",
    expire: "Block expired",
    spare: "Block lifted for a protected address",
    unblock: "Block lifted",
    unexempt: "Exemption removed",
    "route-released": "Traefik confirmed the route is gone",
    "detector-restart": "CrowdSec's alert numbers started over",
    resume: "Blocking came back by itself",
    withdraw: "Confirmed terms withdrawn",
    setup: "Setup run on Edge",
    restore: "Earlier exemptions restored",
    "central-connect": "Connected to CrowdSec's Central API",
    "central-refresh": "Connection to the Central API refreshed",
    "central-disconnect": "Disconnected from CrowdSec's Central API",
    enroll: "Console enrolment asked for at the Edge console",
};

const automatic: Readonly<Partial<Record<string, string>>> = {
    "edge:agent": "Edge, automatically",
    "edge:guard": "Edge's timed return",
    "edge:console": "Edge console",
};

/** Name who made a recorded change: an operator, or the part of Edge that acted by itself.
 * @param actor - The identity Edge recorded.
 * @param compact - Abbreviate an account identifier for a list.
 * @returns A readable label.
 */
export function who(actor: string, compact = false) {
    return automatic[actor] ?? formatJobActor(actor, compact);
}

/**
 * Format list counts without turning a missing measurement into zero.
 * @param count - The last measurement, or null if Edge could not calculate it.
 * @returns A grouped count or an explicit unknown value.
 */
function known(count: number | null) {
    return count === null ? "Not known" : count.toLocaleString("en");
}

/** Translate a router observation without assigning an Edge block or a website to it.
 * @param report - Recent incoming reports read independently from Monitor.
 * @returns Read-only records with the router's packet counts and action.
 */
function routerRows(report?: RouterReport): SecurityRow[] {
    return (report?.entries ?? []).map(({ id, event }) => {
        const title = {
            cins: "CINS reputation",
            dshield: "DShield reputation",
            zmap: "ZMap scan",
            scan: "Network scan",
            other: "Inbound threat",
        }[event.signal];
        const state = { allowed: "Allowed", blocked: "Blocked", unknown: "Unknown" }[
            event.action
        ];
        const tone = event.action === "allowed" ? "warning" : "neutral";
        const destination = [event.protocol, event.port].filter(Boolean).join(" ");
        const packets =
            event.packets === null
                ? ""
                : known(event.packets) + (event.packets === 1 ? " packet" : " packets");
        return {
            id: "unifi:" + id,
            router: true,
            icon: Router,
            color: colors[tone],
            title,
            subtitle: [event.client, destination].filter(Boolean).join(" · "),
            heading: "UniFi · " + title + " · " + event.client,
            when: event.at,
            whenLabel: "Detected",
            measure: packets,
            tone,
            state,
            facts: [
                { label: "Source IP", value: event.client },
                ...countryFact(event.country),
                ...(destination ? [{ label: "Destination", value: destination }] : []),
                { label: "Router action", value: state },
                { label: "Detected", value: event.at, time: true },
                { label: "Packets", value: known(event.packets) },
                { label: "Return packets", value: known(event.replies) },
                { label: "Severity", value: event.severity + " / 10" },
                ...(event.signature === null
                    ? []
                    : [{ label: "Signature ID", value: String(event.signature) }]),
                { label: "Source", value: "UniFi IDS/IPS" },
            ],
        };
    });
}

/** Build one list from the corresponding independent observation.
 * @param view - The list to show.
 * @param status - The stored Edge security status, if available.
 * @param report - The separate UniFi reports from Monitor.
 * @returns Records in source order, newest first where time applies.
 */
export function securityRows(
    view: SecurityView,
    status?: SecurityStatus | null,
    report?: RouterReport
): SecurityRow[] {
    if (view === "router") return routerRows(report);
    if (!status) return [];
    const label = (name: string) =>
        status.scenarios.find((row) => row.name === name)?.label ?? name;
    const meaning = (name: string) =>
        status.scenarios.find((row) => row.name === name)?.description ?? "";
    const selected = status.terms?.hosts.join(", ");
    const blockTarget = (
        block: SecurityStatus["blocks"][number],
        kept: boolean
    ): NonNullable<SecurityRow["target"]> => ({
        client: block.client,
        action: kept ? "drop" : "unblock",
        source: label(block.scenario) + " · CrowdSec #" + block.alert,
        since: block.since,
        until: block.until,
    });
    if (view === "hits")
        return status.hits.map((row) => {
            const source = status.central.sources.find((item) => item.key === row.source);
            const enforced = status.terms?.lists.includes(row.source) ?? false;
            return {
                id: "hit:" + row.client,
                icon: ListX,
                color: row.refused ? "text-rose-400" : "text-amber-300",
                title: row.client,
                subtitle: (source?.name ?? row.source) + " · " + row.host,
                whenLabel: "Last seen",
                when: row.lastAt,
                measure: requests(row.requests),
                tone: row.refused ? "danger" : "warning",
                state: row.refused ? "Refused" : "Served",
                heading: "Listed address",
                ...(status.exemptions.some((item) => item.client === row.client)
                    ? {}
                    : {
                          target: {
                              action: "exempt" as const,
                              client: row.client,
                              source: source?.name ?? row.source,
                              since: row.firstAt,
                          },
                      }),
                facts: [
                    { label: "Address", value: row.client },
                    ...countryFact(row.country),
                    { label: "Last list", value: source?.name ?? row.source },
                    { label: "Last app", value: row.host },
                    {
                        label: "Blocking scope",
                        value: enforced && selected ? selected : "None",
                    },
                    { label: "First seen", value: row.firstAt, time: true },
                    { label: "Last seen", value: row.lastAt, time: true },
                    { label: "Requests", value: String(row.requests) },
                    { label: "Requests refused", value: String(row.refused) },
                ],
            };
        });
    if (view === "lists")
        return status.central.sources.map((row) => {
            const enforced = row.confirmed;
            const evaluated = !status.terms || enforced;
            const addresses =
                row.addresses === 1 ? "1 address" : known(row.addresses) + " addresses";
            const ranges = row.ranges === 1 ? "1 range" : known(row.ranges) + " ranges";
            return {
                id: "list:" + row.key,
                icon: ListChecks,
                color: enforced ? "text-rose-400" : "text-primary-400",
                title: row.name,
                subtitle: row.ranges ? addresses + " · " + ranges : addresses,
                whenLabel: "Updated",
                when: row.updatedAt ?? null,
                measure:
                    evaluated && row.eligible !== null
                        ? known(row.eligible) + " eligible"
                        : "",
                tone: enforced ? "danger" : "neutral",
                state: enforced ? "Block enabled" : "Observe only",
                heading: "External list",
                facts: [
                    { label: "List", value: row.name },
                    {
                        label: "Blocking scope",
                        value: enforced && selected ? selected : "None",
                    },
                    { label: "Single addresses", value: known(row.addresses) },
                    {
                        label: "Ranges",
                        value: known(row.ranges),
                        detail: "Ranges are never blocked.",
                    },
                    {
                        label: "Other entries",
                        value: known(row.other),
                        detail: "Informational only.",
                    },
                    ...(evaluated
                        ? [
                              {
                                  label: "Eligible",
                                  value: known(row.eligible),
                              },
                              {
                                  label: "Never blocked",
                                  value: known(row.protected),
                                  detail: "Own, private, trusted or exempt addresses.",
                              },
                              {
                                  label: "Over the limit",
                                  value: known(row.over),
                                  detail:
                                      "Limit · " +
                                      status.limits.listed.toLocaleString("en") +
                                      " addresses",
                              },
                          ]
                        : []),
                    ...(row.updatedAt
                        ? [{ label: "Updated", value: row.updatedAt, time: true }]
                        : []),
                    ...(row.until
                        ? [
                              {
                                  label: "Last expiry",
                                  value: row.until,
                                  time: true,
                              },
                          ]
                        : []),
                ],
            };
        });
    if (view === "blocks") {
        // A kept block refuses nobody: Edge is in Observe and brings it back with the
        // confirmed terms.
        const rows = (blocks: SecurityStatus["blocks"], kept: boolean): SecurityRow[] =>
            blocks.map((row) => ({
                id: "block:" + row.client,
                icon: Ban,
                color: kept ? "text-amber-300" : "text-rose-400",
                title: row.client,
                subtitle: label(row.scenario) + " · " + row.host,
                whenLabel: "Expires",
                when: row.until,
                measure: kept ? "Not refused now" : row.rejected + " refused",
                tone: kept ? "warning" : "danger",
                state: kept ? "Kept" : "Blocked",
                heading: kept ? "Kept block" : "Local block",
                rule: meaning(row.scenario),
                target: blockTarget(row, kept),
                facts: [
                    { label: "Address", value: row.client },
                    ...countryFact(row.country),
                    {
                        label: "Source",
                        value: "CrowdSec alert " + row.alert,
                    },
                    { label: "Rule", value: label(row.scenario) },
                    kept
                        ? {
                              label: "Effect",
                              value: "Not refused now",
                              detail: "Resumes with blocking unless it expires first.",
                          }
                        : {
                              label: "Effect",
                              value: "Refused on " + (selected ?? row.host),
                          },
                    { label: "Detected on", value: row.host },
                    {
                        label: kept ? "First blocked" : "Blocked since",
                        value: row.since,
                        time: true,
                    },
                    { label: "Expires", value: row.until, time: true },
                    {
                        label: kept ? "Requests refused earlier" : "Requests refused",
                        value: String(row.rejected),
                    },
                ],
            }));
        return [...rows(status.blocks, false), ...rows(status.keptBlocks, true)];
    }
    if (view === "exemptions")
        return status.exemptions.map((row) => ({
            id: "exemption:" + row.client,
            icon: ShieldCheck,
            color: "text-accent-300",
            title: row.client,
            subtitle: row.reason,
            whenLabel: "Expires",
            when: row.until ?? null,
            whenText: "No expiry",
            measure: who(row.actor, true),
            tone: "info",
            state: "Exempt",
            heading: "Exemption",
            target: {
                client: row.client,
                action: "unexempt",
                source: who(row.actor),
                since: row.at,
                until: row.until,
            },
            facts: [
                { label: "Address", value: row.client },
                {
                    label: "Effect",
                    value: "Local and list blocks bypassed",
                },
                { label: "Details", value: row.reason },
                { label: "Granted by", value: who(row.actor) },
                { label: "Granted", value: row.at, time: true },
                row.until
                    ? { label: "Until", value: row.until, time: true }
                    : {
                          label: "Until",
                          value: "An operator removes it",
                      },
            ],
        }));
    if (view === "history")
        return status.history.map((row) => ({
            // New entries are prepended. Keep the inspector on the same event.
            id:
                "history:" +
                row.at +
                ":" +
                row.action +
                ":" +
                encodeURIComponent(row.target),
            icon: History,
            color: "text-primary-400",
            title: actions[row.action] ?? row.action,
            subtitle: [row.target, row.outcome].filter(Boolean).join(" · "),
            whenLabel: "At",
            when: row.at,
            measure: who(row.actor, true),
            tone: "neutral",
            state: row.target ? "Change" : "Mode",
            heading: "Recorded change",
            facts: [
                { label: "Change", value: actions[row.action] ?? row.action },
                { label: "Target", value: row.target || "The mode" },
                { label: "By", value: who(row.actor) },
                { label: "At", value: row.at, time: true },
                { label: "Details", value: label(row.reason) || "Not given" },
                { label: "Result", value: row.outcome },
            ],
        }));
    if (view === "coverage")
        return status.coverage.map((row) => ({
            id: "coverage:" + row.source,
            icon: row.available ? Eye : EyeOff,
            color: row.available ? "text-emerald-300" : "text-primary-400",
            title: row.source,
            subtitle: row.detail,
            whenLabel: "Last seen",
            when: row.lastAt ?? null,
            measure: "",
            tone: row.available ? "positive" : "neutral",
            state: row.available ? "Covered" : "Not covered",
            heading: "Data source",
            facts: [
                { label: "Source", value: row.source },
                { label: "Coverage", value: row.available ? "Covered" : "Not covered" },
                { label: "What it means", value: row.detail },
                ...(row.lastAt
                    ? [{ label: "Last seen", value: row.lastAt, time: true }]
                    : []),
            ],
        }));
    // The journal is bounded by record count. Only the traffic chart has a time window.
    return status.detections
        .filter((row) => view === "detections" || candidate(row, status.actual))
        .map((row) => {
            const [tone, state, explanation] = outcomes[row.outcome];
            // A report can name the whole /64 without identifying a single sender.
            const client =
                row.outcome === "no-single-address" || row.client === row.counted?.network
                    ? null
                    : row.client;
            const blocked = status.blocks.find((block) => block.client === client);
            const held = status.keptBlocks.find((block) => block.client === client);
            const current = blocked ?? held;
            return {
                // Alert numbers start over when CrowdSec's database is replaced.
                // One alert can name several addresses of a /64.
                id: "detection:" + row.alert + ":" + row.at + ":" + row.client,
                icon: client ? ShieldAlert : ShieldQuestion,
                color: colors[tone],
                title: label(row.scenario),
                subtitle:
                    (row.client || row.counted?.network || "Client not named") +
                    " · " +
                    (row.host || "Unknown app"),
                whenLabel: "Detected",
                when: row.at,
                // Several addresses can share one alert. Only attribute retained
                // requests from this address to it, never the whole /64's total.
                measure:
                    client && row.counted
                        ? requests(row.counted.sent, row.counted.kept < row.events)
                        : requests(row.events),
                tone,
                state,
                heading: "Detection",
                rule: meaning(row.scenario),
                ...(current ? { target: blockTarget(current, !blocked) } : {}),
                facts: [
                    ...(client === null
                        ? []
                        : [
                              { label: "Client", value: client || "Unknown" },
                              ...countryFact(row.country),
                          ]),
                    { label: "App", value: row.host || "Unknown" },
                    { label: "Source", value: "CrowdSec alert " + row.alert },
                    ...(row.hub
                        ? [
                              {
                                  label: row.counted ? "Hub match in /64" : "Hub match",
                                  value: "HTTP Generic BF · #" + row.hub,
                              },
                          ]
                        : []),
                    {
                        label: row.counted ? "Alert total" : "Requests counted",
                        value: String(row.events),
                    },
                    ...countedFacts(row.counted, client),
                    { label: "Detected", value: row.at, time: true },
                    {
                        label: "At detection",
                        value: state,
                        detail: row.shield ? shields[row.shield] : explanation,
                    },
                    ...(current
                        ? [
                              {
                                  label: blocked ? "Blocked until" : "Kept until",
                                  value: current.until,
                                  time: true,
                              },
                          ]
                        : []),
                ],
            };
        });
}
