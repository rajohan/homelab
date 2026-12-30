import type {
    EdgeRequest,
    RouterReport,
    SecurityChange,
    SecurityOverview,
    SecurityStatus,
} from "@homelab/contracts/security";

import type { RequestLoader } from "../../apps/dashboard/src/browser/features/security/SecurityRequests";
import seed from "../src/dev/security.json";

export const securityStates = [
    "Observe",
    "Trial",
    "Blocking",
    "Coming back",
    "Needs a new trial",
    "Administration failed",
    "Awaiting setup",
    "Setup open",
    "Set up again",
    "Out of date",
    "No answer",
    "Not available",
] as const;
export type SecurityState = (typeof securityStates)[number];

/** Page synthetic traffic for the selected example, using documentation addresses only.
 * @param overview - The same hourly totals as the chart in this example.
 * @returns A local source for the real search, scrolling and inspector.
 */
export function requestDemo(overview: SecurityOverview): RequestLoader {
    return ({ hour, search, before, refused: refusedOnly }) => {
        const start = Date.parse(hour);
        const slot = overview.status?.traffic.hours.find(
            (row) => Date.parse(row.hour) === start
        );
        const total = slot?.requests ?? 0;
        const end = Math.min(Date.parse(overview.capturedAt ?? hour), start + 3_600_000);
        const matches: EdgeRequest[] = [];
        for (let i = 0; i < total && slot && matches.length <= 50; i++) {
            const id = (total - i).toString(16).padStart(48, "0");
            if (before && id >= before) continue;
            let refused: EdgeRequest["refused"] = null;
            if (i < slot.rejected) refused = "local";
            else if (i < slot.rejected + slot.listed) refused = "list";
            if (refusedOnly && !refused) continue;
            const local = !refused && i % 5 === 1;
            const remote =
                i % 4 === 2
                    ? "2001:db8:ab01:2:1234:5678:9abc:def0"
                    : "198.51.100." + ((i % 230) + 1);
            const country = i % 2 ? "SE" : "NO";
            const entry: EdgeRequest = {
                id,
                at: new Date(
                    end - Math.floor(((end - start) * (i + 1)) / (total + 1))
                ).toISOString(),
                client: local ? "192.168.1.42" : remote,
                local,
                country: local || i % 6 === 5 ? null : country,
                host: overview.status?.eligibleHosts[i % 3] ?? null,
                method: i % 4 ? "GET" : "POST",
                status: refused
                    ? 403
                    : ([200, 302, 499, 404, 200, 503, 204, 403][i % 8] ?? 200),
                durationUs: [54_123, 720, 2_346_000, 43_200][i % 4] ?? null,
                bytes: refused ? 9 : (i % 10) * 3892,
                refused,
            };
            const fields = [entry.host, entry.client, entry.method, entry.status].join(
                " "
            );
            if (!search || fields.toLowerCase().includes(search.toLowerCase()))
                matches.push(entry);
        }
        return Promise.resolve({
            hour,
            entries: matches.slice(0, 50),
            next: matches.length > 50 ? matches[49]!.id : null,
            incomplete: !!overview.stale,
        });
    };
}

const actor = "human:00000000-0000-4000-8000-000000000001";

/** A separate receiver can still report when Edge is unavailable.
 * @param state - The conditions represented by this local example.
 * @returns Synthetic incoming traffic with no real client addresses.
 */
export function routerDemo(state: SecurityState): RouterReport {
    const now = Date.now();
    const at = (minutes: number) => new Date(now - minutes * 60_000).toISOString();
    const waiting = state === "Awaiting setup" || state === "Set up again";
    const report: RouterReport = {
        receiverAt:
            state === "Not available" || state === "Awaiting setup"
                ? null
                : at(state === "Out of date" ? 30 : 1),
        lastCef: null,
        incomplete: state === "Administration failed",
        truncated: false,
        entries: [],
    };
    if (waiting || !report.receiverAt) return report;
    report.lastCef = at(36);
    const first = {
        at: at(36),
        client: "203.0.113.121",
        country: "GB",
        protocol: "TCP",
        port: 443,
        packets: 1,
        replies: 0,
        severity: 7,
        signal: "cins",
        signature: 123_456,
        action: "allowed",
    } as const;
    if (state !== "Setup open")
        report.entries = [
            { id: "1", event: first },
            {
                id: "2",
                event: {
                    ...first,
                    at: at(55),
                    client: "2001:db8:7b:5::5",
                    country: "NL",
                    signal: "zmap",
                    packets: 7,
                    replies: 3,
                    signature: 100_300,
                },
            },
            {
                id: "3",
                event: {
                    ...first,
                    at: at(632),
                    client: "198.51.100.21",
                    country: null,
                    signal: "other",
                    action: "blocked",
                    replies: null,
                    packets: null,
                    signature: null,
                },
            },
        ];
    return report;
}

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

const measured: NonNullable<SecurityChange["measured"]> = {
    trialUntil: null,
    untried: null,
    open: null,
    answered: null,
    client: null,
    lifted: null,
    list: null,
    exempt: null,
    exemptUntil: null,
    effective: null,
    checks: null,
    removed: null,
    installed: null,
    complete: null,
    registered: null,
    reached: null,
    enrolled: null,
    restarted: null,
    restored: null,
    skipped: null,
};

/** Build what the dashboard would be given in one state, from documentation addresses only.
 * @param state - The mode or data condition to show.
 * @returns A complete overview as the security operation returns it.
 */
export function securityDemo(state: SecurityState): SecurityOverview {
    const now = Date.now();
    const at = (minutes: number) => new Date(now + minutes * 60_000).toISOString();
    const empty: SecurityOverview = {
        configured: false,
        controls: false,
        busy: false,
        capturedAt: null,
        stale: false,
        answered: null,
        status: null,
        change: null,
        kept: null,
    };
    if (state === "Not available") return empty;
    if (state === "No answer") return { ...empty, configured: true, answered: false };
    // An Edge of the earlier release: the dashboard does not ask it for a status yet.
    if (state === "Awaiting setup")
        return {
            ...empty,
            configured: true,
            setupHint: "Review and apply the updater's sudo rule.",
        };
    const age = state === "Out of date" ? -12 : 0;
    const base = resolve(seed, now + age * 60_000) as {
        status: SecurityStatus;
        change: SecurityChange;
    };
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
    const [media = "", , app = ""] = status.eligibleHosts;
    // The one detection that can block. One that only reports is never a term.
    const signins = status.scenarios.find((row) => row.blocks)?.name ?? "";
    const missing = "homelab/edge-missing-burst";
    const lists = ["community"];
    const overview: SecurityOverview = {
        ...empty,
        configured: true,
        controls: true,
        capturedAt: at(age),
        stale: age !== 0,
        answered: age === 0,
        status,
        change: base.change,
        kept: {
            installation: status.installation,
            keptAt: at(0),
            exemptions: status.exemptions.map((row) => ({
                client: row.client,
                until: row.until ?? null,
                reason: row.reason,
            })),
            hosts: [media],
            scenarios: [signins],
            lists: [],
            banMinutes: 15,
        },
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
    // A new Edge with this release's files and nothing else: no program, no unit
    // running, no registration, nothing detected and nothing kept from before.
    if (state === "Setup open" || state === "Set up again") {
        const again = state === "Set up again";
        const open: Readonly<Record<string, readonly [string, string]>> = {
            programs: ["setup", "CrowdSec or cscli is not installed."],
            services: [
                "setup",
                "Not enabled or not running: crowdsec.service, homelab-security-guard.timer, homelab-security-sync.timer.",
            ],
            detector: ["setup", "CrowdSec does not run yet."],
            agents: ["setup", "The agent and guard timers do not run yet."],
            signins: [
                "host-files",
                "The route that logs Auth's sign-in answers is missing, so refused sign-ins are not detected.",
            ],
        };
        return {
            ...overview,
            change: null,
            kept: again
                ? {
                      ...overview.kept,
                      installation: "an-earlier-installation",
                      keptAt: at(-4300),
                      exemptions: [
                          {
                              client: "2001:db8:44::7",
                              until: null,
                              reason: "A relative's connection that the community list names.",
                          },
                          {
                              client: "203.0.113.61",
                              until: at(550),
                              reason: "A family member's connection at a hotel.",
                          },
                      ],
                      hosts: [media, app],
                      scenarios: [signins],
                      lists,
                      banMinutes: 30,
                  }
                : null,
            status: {
                ...status,
                revision: 0,
                requested: null,
                setup: again
                    ? status.setup
                    : {
                          complete: false,
                          steps: status.setup.steps.map((step) => {
                              const [action, detail] = open[step.key] ?? [];
                              return action
                                  ? {
                                        ...step,
                                        done: false,
                                        action,
                                        detail: detail ?? null,
                                    }
                                  : step;
                          }),
                      },
                health: {
                    ...status.health,
                    missing: again
                        ? []
                        : [
                              "The guard that returns Edge to Observe has not run in the last minute. Blocking stays unavailable until it runs.",
                              "Edge has not read CrowdSec's detections in the last 90 seconds. Blocking stays unavailable until it does.",
                          ],
                },
                coverage: again
                    ? status.coverage
                    : status.coverage.map((row) => ({
                          ...row,
                          available: false,
                          lastAt: null,
                      })),
                central: {
                    ...status.central,
                    registered: false,
                    connected: false,
                    checkedAt: null,
                    reached: null,
                    reachedAt: null,
                    enrolled: false,
                    readAt: null,
                    sources: [],
                },
                // The new installation has read the log for three hours, in Observe and
                // without a list, and made the three detections it lists.
                traffic: again
                    ? {
                          ...status.traffic,
                          hours: status.traffic.hours.slice(-3).map((hour, index) => ({
                              ...hour,
                              rejected: 0,
                              listed: 0,
                              matched: 0,
                              detections: index,
                          })),
                      }
                    : { ...status.traffic, readAt: null, lastEventAt: null, hours: [] },
                detections: again ? status.detections.slice(0, 3) : [],
                hits: [],
                exemptions: [],
                history: again
                    ? [
                          {
                              at: at(-170),
                              actor,
                              action: "setup",
                              target: "",
                              reason: "Edge was replaced.",
                              outcome: "Installed crowdsec and cscli. Detection runs.",
                          },
                      ]
                    : [],
            },
        };
    }
    const trial = state === "Trial";
    const blocking = state === "Blocking";
    const since = trial ? -2 : -34;
    const terms = {
        hosts: [media, app],
        scenarios: [signins],
        lists: trial ? [] : lists,
        banMinutes: 15,
    };
    const policy = { ...terms, confirmedAt: at(-30), actor };
    // Confirmed Block that an ordinary restart interrupted, one that ended for a reason
    // Edge does not recover from by itself, and a trial that Keep blocking ended because
    // Auth did not answer its health check.
    if (!trial && !blocking) {
        const resumes = state === "Coming back";
        const failed = state === "Administration failed";
        const reasons: Partial<Record<SecurityState, string>> = {
            "Coming back": "Edge restarted.",
            "Administration failed":
                "auth.example.test answered its health check with HTTP 503 over IPv4.",
        };
        const reason =
            reasons[state] ??
            "The clock on Edge was set back. The checks did not pass in time for blocking to come back by itself.";
        return {
            ...overview,
            // Keep blocking was refused: the trial ended and nothing was confirmed.
            change: failed
                ? {
                      id: "00000000-0000-7000-8000-000000000003",
                      action: "confirm",
                      at: at(-3),
                      refused: "Auth or the dashboard failed its check through Edge.",
                      measured: null,
                  }
                : overview.change,
            status: {
                ...status,
                revision: status.revision + 3,
                requested: { mode: "block", at: at(since), actor },
                administration: {
                    checkedAt: at(failed ? -3 : since),
                    failure: failed ? reason : null,
                },
                returned: { at: at(-3), reason, resumes, confirmed: !failed },
                divergence: failed
                    ? null
                    : {
                          since: at(-3),
                          reason,
                          resumes,
                          waiting: resumes
                              ? [
                                    "Edge has not read Traefik's access log in the last 90 seconds. Blocking stays unavailable until it does.",
                                ]
                              : [],
                          action: resumes ? "wait" : "activate",
                      },
                policy: resumes ? policy : null,
                keptBlocks: resumes
                    ? [
                          {
                              client: "203.0.113.140",
                              alert: 43,
                              scenario: signins,
                              host: "auth.example.test",
                              since: at(-6),
                              until: at(9),
                              rejected: 37,
                          },
                      ]
                    : [],
                history: [
                    {
                        at: at(-3),
                        actor: failed ? actor : "edge:guard",
                        action: "return-to-observe",
                        target: "",
                        reason,
                        outcome: resumes
                            ? "The block route was removed. The confirmed terms come back when every check passes. Blocks kept until then: 1."
                            : "The block route was removed. Blocks lifted: 2.",
                    },
                    ...status.history,
                ],
            },
        };
    }
    const blocks = [
        {
            client: "203.0.113.140",
            alert: 43,
            scenario: signins,
            host: "auth.example.test",
            since: at(trial ? -1 : -6),
            until: at(trial ? 14 : 9),
            rejected: trial ? 12 : 37,
        },
        ...(trial
            ? []
            : [
                  {
                      client: "2001:db8:77::15",
                      alert: 44,
                      scenario: signins,
                      host: "auth.example.test",
                      since: at(-2),
                      until: at(13),
                      rejected: 4,
                  },
              ]),
    ];
    const refused = blocks.reduce((sum, block) => sum + block.rejected, 0);
    const listed = trial ? 0 : 19;
    const hours = status.traffic.hours.map((hour, index, all) =>
        index === all.length - 1
            ? {
                  ...hour,
                  rejected: hour.rejected + refused,
                  listed,
                  matched: trial ? hour.matched : 0,
                  detections: hour.detections + blocks.length + (trial ? 0 : 2),
              }
            : hour
    );
    return {
        ...overview,
        kept: overview.kept && { ...overview.kept, ...terms },
        change: {
            id: "00000000-0000-7000-8000-000000000002",
            action: trial ? "activate" : "confirm",
            at: at(trial ? since : -30),
            refused: null,
            measured: {
                ...measured,
                trialUntil: trial ? at(3) : null,
                untried: trial ? null : [app],
            },
        },
        status: {
            ...status,
            revision: status.revision + (trial ? 1 : 2),
            actual: trial ? "trial" : "block",
            requested: { mode: "block", at: at(since), actor },
            administration: { checkedAt: at(since), failure: null },
            terms: {
                ...terms,
                since: at(since),
                deadline: trial ? at(3) : null,
                routeConfirmedAt: at(0),
                tried: [
                    {
                        host: media,
                        answered: trial ? 9 : 1180,
                        redirected: trial ? 2 : 31,
                        inside: trial ? 4 : 260,
                        lastOutsideAt: at(0),
                    },
                    {
                        host: app,
                        answered: trial ? 0 : 57,
                        redirected: 0,
                        inside: trial ? 3 : 12,
                        lastOutsideAt: trial ? null : at(-4),
                    },
                ],
                actor,
            },
            policy: trial ? null : policy,
            central: {
                ...status.central,
                enforced: trial ? 0 : 14_829,
                publishedAt: trial ? null : at(-4),
                sources: status.central.sources.map((row) =>
                    !trial && lists.includes(row.key)
                        ? { ...row, confirmed: true }
                        : {
                              ...row,
                              confirmed: false,
                              eligible: null,
                              protected: null,
                              over: null,
                          }
                ),
            },
            blocks,
            hits: status.hits.map((row, index) => {
                // What the list route refused in the last hour, on the two rows of the
                // confirmed list. Their sum is the chart's count for that hour.
                if (trial || row.source !== "community") {
                    return row;
                }
                const more = row.host === "media.example.test" ? 8 : listed - 8;
                return {
                    ...row,
                    lastAt: at(-3 - index),
                    requests: row.requests + more,
                    refused: more,
                };
            }),
            traffic: { ...status.traffic, hours },
            detections: [
                ...(trial
                    ? []
                    : [
                          // A burst of missing pages is reported in Block too, and
                          // the client it names is served.
                          {
                              alert: 46,
                              hub: null,
                              at: at(0),
                              scenario: missing,
                              client: "198.51.100.88",
                              events: 41,
                              host: media,
                              outcome: "report-only" as const,
                              shield: null,
                              counted: null,
                          },
                          // Auth still answers a blocked client, so it can be
                          // detected again while its block lasts.
                          {
                              alert: 45,
                              hub: null,
                              at: at(-1),
                              scenario: signins,
                              client: "203.0.113.140",
                              events: 13,
                              host: "auth.example.test",
                              outcome: "already-blocked" as const,
                              shield: null,
                              counted: null,
                          },
                      ]),
                ...blocks.map((block) => ({
                    alert: block.alert,
                    hub: block.alert === 43 ? 27 : null,
                    at: block.since,
                    scenario: block.scenario,
                    client: block.client,
                    events: 13,
                    host: block.host,
                    outcome: "blocked" as const,
                    shield: null,
                    // An IPv6 client is counted by its /64. This sender made 11 of the
                    // 13 refused sign-ins and a neighbour the other two, so only it is
                    // blocked.
                    counted: block.client.includes(":")
                        ? {
                              network: "2001:db8:77::/64",
                              kept: 13,
                              addresses: 2,
                              sent: 11,
                          }
                        : null,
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
                              reason: "The dashboard and the media app answered on mobile data.",
                              outcome:
                                  "Block is confirmed. Asked for from outside during the trial: " +
                                  media +
                                  ". Not asked for from outside: " +
                                  app +
                                  ".",
                          },
                      ]),
                {
                    at: at(since),
                    actor,
                    action: "activate",
                    target: media + ", " + app,
                    reason: "Repeated refused sign-ins against the media app.",
                    outcome: "Block is on trial for 5 minutes. Blocks last 15 minutes.",
                },
                ...status.history,
            ].toSorted((a, b) => Date.parse(b.at) - Date.parse(a.at)),
        },
    };
}
