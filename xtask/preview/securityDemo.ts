import type {
    SecurityChange,
    SecurityOverview,
    SecurityStatus,
} from "@homelab/contracts/security";

import seed from "../src/dev/security.json";

export const securityStates = [
    "Observe",
    "Trial",
    "Blocking",
    "Out of date",
    "Not set up",
] as const;
export type SecurityState = (typeof securityStates)[number];

const actor = "human:00000000-0000-4000-8000-000000000001";

/** Turn the placeholders of the shared synthetic status into times around now.
 * @param value - Any part of the seeded status.
 * @param now - The moment the example is opened.
 * @returns The same value with `@m:` minutes, `@h:` whole hours and the actor filled in.
 */
function resolve(value: unknown, now: number): unknown {
    if (typeof value === "string") {
        if (value === "@actor") return actor;
        const match = /^@([hm]):(-?\d+)$/u.exec(value);
        if (!match) return value;
        const hour = Math.floor(now / 3_600_000) * 3_600_000;
        return new Date(
            match[1] === "h"
                ? hour + Number(match[2]) * 3_600_000
                : now + Number(match[2]) * 60_000
        ).toISOString();
    }
    if (Array.isArray(value)) return value.map((item) => resolve(item, now));
    if (value && typeof value === "object")
        return Object.fromEntries(
            Object.entries(value).map(([key, item]) => [key, resolve(item, now)])
        );
    return value;
}

/** Build what the dashboard would be given in one state, from documentation addresses only.
 * @param state - The mode or data condition to show.
 * @returns A complete overview as the security operation returns it.
 */
export function securityDemo(state: SecurityState): SecurityOverview {
    const now = Date.now();
    const at = (minutes: number) => new Date(now + minutes * 60_000).toISOString();
    if (state === "Not set up")
        return {
            configured: false,
            controls: false,
            busy: false,
            capturedAt: null,
            stale: false,
            status: null,
            change: null,
        };
    const base = resolve(seed, now) as { status: SecurityStatus; change: SecurityChange };
    const age = state === "Out of date" ? -12 : 0;
    const status: SecurityStatus = {
        ...base.status,
        checkedAt: at(age),
        health: {
            ...base.status.health,
            guardAt: at(age),
            agentAt: at(age),
            detectorAt: at(age),
        },
    };
    const overview: SecurityOverview = {
        configured: true,
        controls: true,
        busy: false,
        capturedAt: at(age),
        stale: age !== 0,
        status,
        change: base.change,
    };
    if (state === "Observe") return overview;
    // Edge did not read the log for four hours, which is not four hours without requests.
    if (state === "Out of date")
        return {
            ...overview,
            status: {
                ...status,
                traffic: {
                    ...status.traffic,
                    hours: status.traffic.hours.filter(
                        (_, index) => index < 9 || index > 12
                    ),
                },
            },
        };
    const trial = state === "Trial";
    const since = trial ? -2 : -34;
    const [media = "", , app = ""] = status.eligibleHosts;
    const [flood = "", denied = "", missing = ""] = status.scenarios.map(
        (row) => row.name
    );
    const blocks = [
        {
            client: "203.0.113.140",
            alert: 42,
            scenario: flood,
            host: media,
            since: at(trial ? -1 : -6),
            until: at(trial ? 14 : 9),
            rejected: trial ? 12 : 37,
        },
        ...(trial
            ? []
            : [
                  {
                      client: "2001:db8:77::15",
                      alert: 43,
                      scenario: denied,
                      host: app,
                      since: at(-2),
                      until: at(13),
                      rejected: 4,
                  },
              ]),
    ];
    const refused = blocks.reduce((sum, block) => sum + block.rejected, 0);
    const hours = status.traffic.hours.map((hour, index, all) =>
        index === all.length - 1
            ? {
                  ...hour,
                  rejected: hour.rejected + refused,
                  detections: hour.detections + blocks.length + (trial ? 0 : 1),
              }
            : hour
    );
    return {
        ...overview,
        change: {
            id: "00000000-0000-7000-8000-000000000002",
            action: trial ? "activate" : "confirm",
            at: at(trial ? since : -30),
            refused: null,
            measured: {
                trialUntil: trial ? at(3) : null,
                served: trial ? null : 214,
                open: null,
                answered: null,
                client: null,
                lifted: null,
                exemptUntil: null,
                effective: null,
                checks: null,
                removed: null,
            },
        },
        status: {
            ...status,
            revision: status.revision + (trial ? 1 : 2),
            actual: trial ? "trial" : "block",
            requested: { mode: "block", at: at(since), actor },
            terms: {
                hosts: [media, app],
                scenarios: [flood, denied, missing],
                banMinutes: 15,
                since: at(since),
                deadline: trial ? at(3) : null,
                verifiedAt: at(0),
                served: trial ? 37 : 1240,
                actor,
            },
            blocks,
            traffic: { ...status.traffic, hours },
            detections: [
                ...(trial
                    ? []
                    : [
                          {
                              alert: 44,
                              at: at(-1),
                              scenario: missing,
                              client: "203.0.113.140",
                              events: 52,
                              host: media,
                              outcome: "already-blocked" as const,
                              shield: null,
                          },
                      ]),
                ...blocks.map((block) => ({
                    alert: block.alert,
                    at: block.since,
                    scenario: block.scenario,
                    client: block.client,
                    events: block.alert === 42 ? 143 : 26,
                    host: block.host,
                    outcome: "blocked" as const,
                    shield: null,
                })),
                ...status.detections.map((row) =>
                    row.outcome === "would-block"
                        ? { ...row, outcome: "before-block" as const }
                        : row
                ),
            ],
            history: [
                ...blocks.map((block) => ({
                    at: block.since,
                    actor: "edge:agent",
                    action: "block",
                    target: block.client,
                    reason: block.scenario,
                    outcome: "Blocked for 15 minutes.",
                })),
                ...(trial
                    ? []
                    : [
                          {
                              at: at(-30),
                              actor,
                              action: "confirm",
                              target: media + ", " + app,
                              reason: "The dashboard and both apps answered from outside.",
                              outcome:
                                  "Block is confirmed. Traefik served 214 requests on the selected names during the trial.",
                          },
                      ]),
                {
                    at: at(since),
                    actor,
                    action: "activate",
                    target: media + ", " + app,
                    reason: "A sign-in flood against the media app.",
                    outcome: "Block is on trial for 5 minutes. Blocks last 15 minutes.",
                },
                ...status.history,
            ].toSorted((a, b) => Date.parse(b.at) - Date.parse(a.at)),
        },
    };
}
