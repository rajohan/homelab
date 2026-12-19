import type { Incident } from "@homelab/contracts/alerts";
import { BreakableName, formatMetric, OpenArrow, Timestamp, useClock } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import {
    BellOff,
    CircleAlert,
    CircleCheck,
    Clock3,
    Radio,
    TriangleAlert,
} from "lucide-react";

import { useDetailLink } from "../../layout/detailLink";
import { resourceLabel } from "../operations/resourceLabel";
import type { IncidentTransition } from "./incidentQueries";
import { IncidentStatus } from "./IncidentStatus";
import { incidentTitle } from "./incidentTitle";

const states = {
    resolved: [CircleCheck, "text-emerald-300"],
    suppressed: [BellOff, "text-primary-400"],
    warning: [TriangleAlert, "text-amber-300"],
    error: [CircleAlert, "text-rose-400"],
    info: [Radio, "text-accent-300"],
    unknown: [Clock3, "text-primary-400"],
} as const;

/** Open a single occurrence while keeping its resource, duration and health visible in the feed.
 * @param props - Observed row, the selected detail ID and current collection availability.
 * @returns A full-width keyboard link to this occurrence.
 */
export function IncidentRow({
    row,
    selected,
    transition,
    unavailable,
}: {
    readonly row: Incident;
    readonly selected: boolean;
    readonly transition?: IncidentTransition["kind"] | undefined;
    readonly unavailable: boolean;
}) {
    const detail = useDetailLink();
    const resolved = row.state === "resolved";
    const showResolution = resolved && transition !== "opened";
    const state = row.state === "active" ? row.severity : row.state;
    const tone = !resolved && unavailable ? "unknown" : state;
    const [Icon, color] = states[tone];
    const now = useClock("minute");
    const start = Date.parse(row.startedAt);
    const seconds = row.resolvedAt
        ? (Date.parse(row.resolvedAt) - start) / 1000
        : (now.getTime() - Math.floor(start / 60_000) * 60_000) / 1000;
    let duration: string | undefined;
    if (
        seconds >= 0 &&
        Number.isFinite(seconds) &&
        (resolved ? row.resolvedAt : !unavailable)
    ) {
        duration =
            seconds < 60 ? "<1m" : formatMetric(Math.floor(seconds / 60) * 60, "seconds");
    }
    return (
        <Link
            {...(transition
                ? detail({ kind: "incident", id: row.id })
                : ({
                      id: `incident-${row.id}`,
                      to: "/alerts",
                      hash: true,
                      hashScrollIntoView: false,
                      resetScroll: false,
                      search: {
                          view: resolved ? "resolved" : "current",
                          incident: row.id,
                      },
                  } as const))}
            aria-current={selected ? "true" : undefined}
            className="incident-line"
        >
            <Icon size={18} aria-hidden="true" className={color} />
            <span className="incident-name">
                <span className="line-clamp-2 font-medium wrap-anywhere">
                    <BreakableName>{incidentTitle(row.name)}</BreakableName>
                </span>
                <span className="line-clamp-2 text-xs wrap-anywhere text-primary-400">
                    {[resourceLabel(row.host), resourceLabel(row.service)]
                        .filter(Boolean)
                        .join(" · ") || "Resource not reported"}
                </span>
            </span>
            <span className="incident-when">
                <span>{showResolution ? "Resolved" : "Started"}</span>
                {showResolution && !row.resolvedAt ? (
                    "Not reported"
                ) : (
                    <Timestamp
                        value={
                            showResolution
                                ? (row.resolvedAt ?? row.startedAt)
                                : row.startedAt
                        }
                    />
                )}
            </span>
            <span className="incident-elapsed">
                {duration && (
                    <>
                        <Clock3 size={13} aria-hidden="true" />
                        {duration}
                    </>
                )}
            </span>
            <span className="incident-state">
                <IncidentStatus incident={row} unavailable={unavailable} />
            </span>
            <OpenArrow />
        </Link>
    );
}
