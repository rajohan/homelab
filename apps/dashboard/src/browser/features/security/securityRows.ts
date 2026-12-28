import type { SecurityStatus } from "@homelab/contracts/security";
import {
    Ban,
    Eye,
    EyeOff,
    History,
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
    "exemptions",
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
    readonly measure: string;
    readonly tone: Tone;
    readonly state: string;
    readonly heading: string;
    readonly facts: readonly SecurityFact[];
    /** The address whose block or exemption an operator can remove from this row. */
    readonly client?: string;
    readonly action?: "unblock" | "unexempt";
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
    };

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
function who(actor: string, compact = false) {
    return automatic[actor] ?? formatJobActor(actor, compact);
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
    if (view === "blocks")
        return status.blocks.map((row) => ({
            id: "block:" + row.client,
            icon: Ban,
            color: "text-rose-400",
            title: row.client,
            subtitle: label(row.scenario) + " · " + row.host,
            whenLabel: "Expires",
            when: row.until,
            measure: row.rejected + " refused",
            tone: "danger",
            state: "Blocked",
            heading: "Active block",
            client: row.client,
            action: "unblock",
            facts: [
                { label: "Address", value: row.client },
                { label: "Source", value: "CrowdSec alert " + row.alert },
                {
                    label: "Rule",
                    value: label(row.scenario),
                    detail: meaning(row.scenario),
                },
                {
                    label: "Effect",
                    value: "Refused on " + (status.terms?.hosts.join(", ") ?? row.host),
                    detail: "Administration paths, Auth and the dashboard are never refused.",
                },
                { label: "Detected on", value: row.host },
                { label: "Blocked since", value: row.since, time: true },
                { label: "Expires", value: row.until, time: true },
                { label: "Requests refused", value: String(row.rejected) },
            ],
        }));
    if (view === "exemptions")
        return status.exemptions.map((row) => ({
            id: "exemption:" + row.client,
            icon: ShieldCheck,
            color: "text-accent-300",
            title: row.client,
            subtitle: row.reason,
            whenLabel: "Until",
            when: row.until,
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
                    value: "New detections are recorded but do not block",
                    detail: "An exemption opens nothing. Sign-in, source limits and rate limits apply as before.",
                },
                { label: "Reason", value: row.reason },
                { label: "Granted by", value: who(row.actor) },
                { label: "Granted", value: row.at, time: true },
                { label: "Until", value: row.until, time: true },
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
    return status.detections
        .filter(
            (row) =>
                view === "detections" ||
                row.outcome === "would-block" ||
                row.outcome === "blocked" ||
                row.outcome === "already-blocked"
        )
        .map((row) => {
            const [tone, state, explanation] = outcomes[row.outcome];
            const blocked = status.blocks.some((block) => block.client === row.client);
            return {
                // Alert numbers start over when CrowdSec's database is replaced.
                id: "detection:" + row.alert + ":" + row.at,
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
