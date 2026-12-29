import type { SecurityStatus } from "@homelab/contracts/security";
import {
    Ban,
    Eye,
    EyeOff,
    History,
    ListChecks,
    ListX,
    type LucideIcon,
    ShieldAlert,
    ShieldCheck,
    ShieldQuestion,
} from "lucide-react";

import { formatJobActor } from "../jobs/jobPresentation";

export const securityViews = [
    "detections",
    "candidates",
    "blocks",
    "hits",
    "exemptions",
    "lists",
    "history",
    "coverage",
] as const;
export type SecurityView = (typeof securityViews)[number];

type Tone = "neutral" | "info" | "positive" | "warning" | "danger";
type Detection = SecurityStatus["detections"][number];

/** A value shown in the detail panel. A timestamp is rendered in the operator's time zone. */
export interface SecurityFact {
    readonly label: string;
    readonly value: string;
    readonly time?: boolean;
    readonly detail?: string;
}

/** One line in any of the security lists, with everything its detail panel shows. */
export interface SecurityRow {
    readonly id: string;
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
    /** The address an operator can change from this row: lift its block, drop the
     * block Edge keeps for it, exempt it from the list that names it, or remove its
     * exemption. */
    readonly client?: string;
    readonly action?: "unblock" | "drop" | "exempt" | "unexempt";
}

const outcomes: Readonly<Record<Detection["outcome"], readonly [Tone, string, string]>> =
    {
        "would-block": [
            "warning",
            "Would block",
            "Nothing is refused in Observe. In Block this client would have been blocked.",
        ],
        blocked: [
            "danger",
            "Blocked",
            "The client was blocked on the selected names for the confirmed time.",
        ],
        "already-blocked": [
            "danger",
            "Already blocked",
            "The client was already blocked when this was detected.",
        ],
        shielded: ["neutral", "Never blocked", "This address is never blocked."],
        exempt: [
            "info",
            "Exempt",
            "An operator exempted this address, so the detection did not block it.",
        ],
        "unknown-client": [
            "neutral",
            "Unknown client",
            "The log did not name one client, so nobody was blocked.",
        ],
        "outside-scope": [
            "neutral",
            "Outside scope",
            "The name or the detection is not among those confirmed for blocking.",
        ],
        "before-block": [
            "neutral",
            "Before blocking",
            "Detected before blocking was confirmed. Such a detection never blocks later.",
        ],
        unverified: [
            "neutral",
            "Not verified",
            "The trusted proxies or the homelab's own addresses were not known, so nobody was blocked.",
        ],
        full: [
            "warning",
            "List full",
            "The block list was full, so the client was not blocked.",
        ],
        "no-single-address": [
            "warning",
            "Nobody blocked",
            "The requests came from several addresses of one IPv6 /64 and no single address sent enough of them. A block names one address, so nobody was blocked.",
        ],
        "report-only": [
            "info",
            "Reported only",
            "This rule reports and never blocks. Auth's own limits slow these sign-ins down.",
        ],
    };

/** What a detection says about the /64 its requests were counted in.
 * @param row - The detection.
 * @returns The facts, or none for a client that is one IPv4 address. */
function countedFacts(row: Detection): readonly SecurityFact[] {
    const counted = row.counted;
    if (!counted) return [];
    return [
        {
            label: "Counted in",
            value: counted.network,
            detail: "An IPv6 client is counted by its /64. A block names one address.",
        },
        {
            label: "Sent by this address",
            value:
                counted.sent > 0
                    ? counted.sent + " of the " + counted.kept + " requests kept"
                    : "No single address sent enough",
            detail:
                "From " +
                counted.addresses +
                (counted.addresses === 1 ? " address" : " addresses") +
                " of the /64. An address is blocked when it sent at least a quarter of them.",
        },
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
 * A count Edge can only give while it knows which addresses it never blocks.
 * @param count - The count, or nothing when Edge could not work it out.
 * @returns The count as text.
 */
function known(count: number | null) {
    return count === null ? "Not known" : String(count);
}

/** Build the rows of one list from the status Edge reported.
 * @param status - The stored security status.
 * @param view - The list to show.
 * @returns Rows in the order Edge reported them, newest first where time applies.
 */
export function securityRows(status: SecurityStatus, view: SecurityView): SecurityRow[] {
    const label = (name: string) =>
        status.scenarios.find((row) => row.name === name)?.label ?? name;
    const meaning = (name: string) =>
        status.scenarios.find((row) => row.name === name)?.description ?? "";
    const selected = status.terms?.hosts.join(", ");
    if (view === "hits")
        return status.hits.map((row) => {
            const source = status.central.sources.find((item) => item.key === row.source);
            const enforced = status.terms?.lists.includes(row.source) ?? false;
            return {
                id: "hit:" + row.client + ":" + row.host + ":" + row.source,
                icon: ListX,
                color: row.refused ? "text-rose-400" : "text-amber-300",
                title: row.client,
                subtitle: (source?.name ?? row.source) + " · " + row.host,
                whenLabel: "Last seen",
                when: row.lastAt,
                measure: row.refused
                    ? row.refused + " refused"
                    : row.requests + " served",
                tone: row.refused ? "danger" : "warning",
                state: row.refused ? "Refused" : "Listed, served",
                heading: "Listed address",
                client: row.client,
                action: "exempt",
                facts: [
                    { label: "Address", value: row.client },
                    {
                        label: "Source",
                        value: source?.name ?? row.source,
                        detail: "An external list CrowdSec received. Edge detected nothing about this address itself.",
                    },
                    {
                        label: "Effect",
                        value:
                            enforced && selected
                                ? "Refused on " + selected
                                : "Counted, not refused",
                        detail: enforced
                            ? "Administration paths, Auth and the dashboard are never refused."
                            : "Edge is in Observe, or this list is not among those confirmed for blocking.",
                    },
                    { label: "Asked for", value: row.host },
                    { label: "First seen", value: row.firstAt, time: true },
                    { label: "Last seen", value: row.lastAt, time: true },
                    { label: "Requests", value: String(row.requests) },
                    { label: "Requests refused", value: String(row.refused) },
                ],
            };
        });
    if (view === "lists")
        return status.central.sources.map((row) => {
            const enforced = status.terms?.lists.includes(row.key) ?? false;
            return {
                id: "list:" + row.key,
                icon: ListChecks,
                color: enforced ? "text-rose-400" : "text-primary-400",
                title: row.name,
                subtitle:
                    row.addresses +
                    " addresses" +
                    (row.ranges ? " · " + row.ranges + " ranges never enforced" : ""),
                whenLabel: "Updated",
                when: row.updatedAt ?? null,
                measure: known(row.eligible) + " enforceable",
                tone: enforced ? "danger" : "neutral",
                state: enforced ? "Enforced" : "Not enforced",
                heading: "External list",
                facts: [
                    { label: "List", value: row.name },
                    {
                        label: "Effect",
                        value:
                            enforced && selected
                                ? "Its addresses are refused on " + selected
                                : "Nothing is refused for this list",
                        detail: "A list is enforced only after an operator selected it in a blocking trial and confirmed it.",
                    },
                    { label: "Single addresses", value: String(row.addresses) },
                    {
                        label: "Ranges",
                        value: String(row.ranges),
                        detail: "Edge refuses single addresses only. A range on a list is never enforced.",
                    },
                    {
                        label: "Other entries",
                        value: String(row.other),
                        detail: "Entries that are not a ban. They are never enforced.",
                    },
                    {
                        label: "Would be refused",
                        value: known(row.eligible),
                        detail: "Single addresses left after the ones Edge never blocks and the ones over the limit.",
                    },
                    {
                        label: "Never blocked",
                        value: known(row.protected),
                        detail: "The homelab's own addresses, private networks, trusted proxies and exempt addresses.",
                    },
                    {
                        label: "Over the limit",
                        value: known(row.over),
                        detail:
                            "Edge refuses at most " +
                            status.limits.listed +
                            " listed addresses.",
                    },
                    ...(row.updatedAt
                        ? [{ label: "Updated", value: row.updatedAt, time: true }]
                        : []),
                    ...(row.until
                        ? [
                              {
                                  label: "Last entry runs out",
                                  value: row.until,
                                  time: true,
                                  detail: "Unless CrowdSec receives the list again before then.",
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
                client: row.client,
                action: kept ? "drop" : "unblock",
                facts: [
                    { label: "Address", value: row.client },
                    {
                        label: "Source",
                        value: "CrowdSec alert " + row.alert,
                        detail: "Detected by CrowdSec on Edge from Edge's own traffic. No external list is involved.",
                    },
                    {
                        label: "Rule",
                        value: label(row.scenario),
                        detail: meaning(row.scenario),
                    },
                    kept
                        ? {
                              label: "Effect",
                              value: "Not refused now",
                              detail: "Edge is in Observe. The block comes back with the confirmed terms once every check passes, until the expiry it had.",
                          }
                        : {
                              label: "Effect",
                              value: "Refused on " + (selected ?? row.host),
                              detail: "Administration paths, Auth and the dashboard are never refused.",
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
            whenLabel: "Until",
            when: row.until ?? null,
            whenText: "Removed by an operator",
            measure: who(row.actor, true),
            tone: "info",
            state: "Exempt",
            heading: "Exemption",
            client: row.client,
            action: "unexempt",
            facts: [
                { label: "Address", value: row.client },
                {
                    label: "Effect",
                    value: "Detections and list entries are recorded but do not block",
                    detail: "An exemption opens nothing. Sign-in, source limits and rate limits apply as before.",
                },
                { label: "Reason", value: row.reason },
                { label: "Granted by", value: who(row.actor) },
                { label: "Granted", value: row.at, time: true },
                row.until
                    ? { label: "Until", value: row.until, time: true }
                    : {
                          label: "Until",
                          value: "An operator removes it",
                          detail: "A lasting exemption survives every new reading of the lists and a restart of Edge.",
                      },
            ],
        }));
    if (view === "history")
        return status.history.map((row, index) => ({
            id: "history:" + index + ":" + row.at,
            icon: History,
            color: "text-primary-400",
            title: actions[row.action] ?? row.action,
            subtitle: row.outcome,
            whenLabel: "At",
            when: row.at,
            measure: who(row.actor, true),
            tone: "neutral",
            state: row.target || "Mode",
            heading: "Recorded change",
            facts: [
                { label: "Change", value: actions[row.action] ?? row.action },
                { label: "Target", value: row.target || "The mode" },
                { label: "By", value: who(row.actor) },
                { label: "At", value: row.at, time: true },
                { label: "Reason", value: label(row.reason) || "Not given" },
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
    // One list answers one question: in Observe who would be blocked, otherwise who was.
    // The other detections of the day stay in the list of all detections.
    const kept: readonly Detection["outcome"][] =
        status.actual === "observe" ? ["would-block"] : ["blocked", "already-blocked"];
    return status.detections
        .filter((row) => view === "detections" || kept.includes(row.outcome))
        .map((row) => {
            const [tone, state, explanation] = outcomes[row.outcome];
            const blocked = status.blocks.some((block) => block.client === row.client);
            const held = status.keptBlocks.some((block) => block.client === row.client);
            return {
                // Alert numbers start over when CrowdSec's database is replaced.
                // One alert can name several addresses of a /64.
                id: "detection:" + row.alert + ":" + row.at + ":" + row.client,
                icon: row.outcome === "unknown-client" ? ShieldQuestion : ShieldAlert,
                color: tone === "neutral" ? "text-primary-400" : "text-amber-300",
                title: label(row.scenario),
                subtitle:
                    (row.client || "Client not named") +
                    " · " +
                    (row.host || "Name not reported"),
                whenLabel: "Detected",
                when: row.at,
                measure: row.events + " requests",
                tone,
                state,
                heading: "Detection",
                ...(blocked ? { client: row.client, action: "unblock" as const } : {}),
                ...(held ? { client: row.client, action: "drop" as const } : {}),
                facts: [
                    { label: "Client", value: row.client || "Not named in the log" },
                    { label: "Name", value: row.host || "Not reported" },
                    {
                        label: "Rule",
                        value: label(row.scenario),
                        detail: meaning(row.scenario),
                    },
                    { label: "Source", value: "CrowdSec alert " + row.alert },
                    { label: "Requests counted", value: String(row.events) },
                    ...countedFacts(row),
                    { label: "Detected", value: row.at, time: true },
                    {
                        label: "Result",
                        value: state,
                        detail: row.shield ? shields[row.shield] : explanation,
                    },
                ],
            };
        });
}
