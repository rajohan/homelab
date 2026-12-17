import { Inspector, LoadingState } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { ArrowUpRight, Boxes } from "lucide-react";
import { type KeyboardEvent, lazy, Suspense, useId, useState } from "react";

import { useDetailLink } from "../../layout/detailLink";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { inventorySearch } from "../operations/inventoryLocation";
import { resourceLabel } from "../operations/resourceLabel";
import type { OverviewReadings } from "./useOverviewReadings";

const MonitoredDirectory = lazy(async () => {
    const module = await import("./MonitoredDirectory");
    return { default: module.MonitoredDirectory };
});

const colors = {
    healthy: "text-emerald-300",
    unhealthy: "text-rose-400",
    unknown: "text-primary-500",
    stopped: "text-amber-300",
};

type Reading = {
    id: string;
    name: string;
    host: string | null;
    state: keyof typeof colors;
};

function point(at: number) {
    const angle = (at * Math.PI) / 50;
    return `${50 + 40 * Math.cos(angle)} ${50 + 40 * Math.sin(angle)}`;
}

// The link's bounds must follow its own arc. A dashed circle still has
// the entire meter as its bounds, so a centered activation hits the group.
function arc(start: number, length: number) {
    const end = point(start + length);
    // Two semicircles also cover the single-resource case.
    if (length === 100) return `M90 50 A40 40 0 1 1 10 50 A40 40 0 1 1 90 50`;
    return `M${point(start)} A40 40 0 ${length > 50 ? 1 : 0} 1 ${end}`;
}

function marks(rows: readonly Reading[]) {
    // At high density group by state. A single failing resource still has an exact link.
    const names = Map.groupBy(rows, (item) => item.name);
    const groups = Map.groupBy(rows, (item) => (rows.length > 96 ? item.state : item.id));
    const step = 100 / (rows.length || 1);
    const gap = rows.length === 1 ? 0 : Math.min(0.9, step * 0.22);
    let offset = 0;
    return Array.from(groups, ([id, group]) => {
        const { name: rawName, host: rawHost, state } = group[0]!;
        const name = resourceLabel(rawName);
        const host = resourceLabel(rawHost);
        const single = group.length === 1;
        const description =
            host && names.get(rawName)!.length > 1 ? name + " · " + host : name;
        const label = single ? description + " · " + state : group.length + " " + state;
        const start = offset * step;
        offset += group.length;
        const length = group.length * step;
        return {
            id,
            state,
            label,
            spoken: single && host ? name + " on " + host + ", " + state : label,
            target: single ? group[0]!.id : undefined,
            stroke: arc(start + gap / 2, length - gap),
            hitArea: arc(start, length),
        };
    });
}

// One tab stop per instrument. Arrow keys traverse the same links as a pointer.
function move(event: KeyboardEvent<HTMLAnchorElement>) {
    if (event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return;
    const group = event.currentTarget.closest(".fleet-link");
    if (!group) return;
    const links = [...group.querySelectorAll<HTMLAnchorElement>("a")];
    const index = links.indexOf(event.currentTarget);
    if (links.length < 2) return;
    const last = links.length - 1;
    const next: Record<string, number> = {
        ArrowRight: index === last ? 1 : index + 1,
        ArrowDown: index === last ? 1 : index + 1,
        ArrowLeft: index <= 1 ? last : index - 1,
        ArrowUp: index <= 1 ? last : index - 1,
        Home: 1,
        End: last,
        Escape: 0,
    };
    if (!Object.hasOwn(next, event.key)) return;
    event.preventDefault();
    links[next[event.key]!]?.focus({ preventScroll: true });
}

/** Link each monitoring group to its inventory. Small groups keep one arc per resource.
 * @param props - Current observations, with stale data excluded by the caller.
 * @returns Three named links with exact healthy counts and inspectable segments.
 */
export function FleetCoverage({ readings: r }: { readonly readings: OverviewReadings }) {
    const detailLink = useDetailLink();
    const [directory, showDirectory] = useInspectorSelection<true>();
    const hint = useId();
    const [pointed, setPointed] = useState<{ hash: string; id: string }>();
    const clear = () => setPointed(undefined);
    const groups = [
        { label: "Hosts & guests", hash: "hosts", rows: r.hosts },
        { label: "Applications", hash: "applications", rows: r.apps },
        { label: "Service checks", hash: "services", rows: r.probes },
    ] as const;
    return (
        <>
            <span id={hint} className="sr-only">
                Use the arrow keys to inspect individual readings. Press Enter to open one
                or Escape to return to the group.
            </span>
            <div aria-label="Monitoring coverage" className="fleet">
                {groups.map(({ label, hash, rows }) => {
                    const healthy = rows.filter(
                        (item) => item.state === "healthy"
                    ).length;
                    const summary =
                        rows.length > 0
                            ? `${healthy} of ${rows.length} healthy`
                            : "No current reading";
                    const parts = marks(rows);
                    const shown =
                        pointed?.hash === hash
                            ? parts.find((p) => p.id === pointed.id)
                            : undefined;
                    return (
                        <div key={hash} className="fleet-link">
                            <Link
                                to="/infrastructure"
                                hash={hash}
                                hashScrollIntoView={false}
                                aria-label={`${label}, ${summary}`}
                                onKeyDown={move}
                                aria-describedby={rows.length > 0 ? hint : undefined}
                                className="fleet-name"
                                onClick={(event) => {
                                    if (
                                        hash !== "applications" ||
                                        event.button !== 0 ||
                                        event.metaKey ||
                                        event.shiftKey ||
                                        event.ctrlKey ||
                                        event.altKey
                                    )
                                        return;
                                    event.preventDefault();
                                    clear();
                                    showDirectory(true);
                                }}
                            >
                                {label}
                            </Link>
                            <span className="fleet-gauge">
                                <svg aria-label={label} viewBox="0 0 100 100" fill="none">
                                    <g>
                                        <circle
                                            r="47"
                                            cx="50"
                                            cy="50"
                                            stroke="currentColor"
                                            strokeOpacity=".3"
                                            strokeWidth="3"
                                            pathLength="120"
                                            strokeDasharray=".33 1.67"
                                        />
                                        <circle
                                            r="40"
                                            cx="50"
                                            cy="50"
                                            stroke="currentColor"
                                            strokeOpacity=".09"
                                            strokeWidth="6"
                                        />
                                        {parts.map(
                                            ({
                                                id,
                                                state,
                                                label: reading,
                                                spoken,
                                                target,
                                                stroke,
                                                hitArea,
                                            }) => {
                                                const identify = () =>
                                                    setPointed({ hash, id });
                                                return (
                                                    <Link
                                                        key={id}
                                                        {...(target
                                                            ? detailLink({
                                                                  kind: "inventory",
                                                                  section: hash,
                                                                  search: inventorySearch(
                                                                      hash,
                                                                      target
                                                                  ),
                                                              })
                                                            : {
                                                                  to: "/infrastructure" as const,
                                                                  hash,
                                                                  hashScrollIntoView: false,
                                                              })}
                                                        tabIndex={-1}
                                                        aria-label={
                                                            hash === "hosts"
                                                                ? reading
                                                                : spoken
                                                        }
                                                        className={`fleet-arc ${colors[state]}`}
                                                        onKeyDown={move}
                                                        onFocus={identify}
                                                        onBlur={clear}
                                                        onMouseEnter={identify}
                                                        onMouseLeave={clear}
                                                    >
                                                        <path
                                                            d={stroke}
                                                            stroke="currentColor"
                                                            strokeWidth="5"
                                                        />
                                                        <path
                                                            d={hitArea}
                                                            stroke="transparent"
                                                            strokeWidth="16"
                                                            pointerEvents="visiblePainted"
                                                        />
                                                    </Link>
                                                );
                                            }
                                        )}
                                    </g>
                                </svg>
                                {rows.length > 0 ? (
                                    <span
                                        className="fleet-total"
                                        data-large={rows.length > 999 || undefined}
                                    >
                                        <strong>{healthy}</strong>
                                        <span> / {rows.length}</span>
                                    </span>
                                ) : (
                                    <span className="text-xs text-primary-400">
                                        No data
                                    </span>
                                )}
                            </span>
                            {shown && (
                                <span className="fleet-reading" aria-hidden="true">
                                    {shown.label}
                                </span>
                            )}
                        </div>
                    );
                })}
            </div>
            {directory && (
                <Inspector
                    title="Monitored applications"
                    returnTo="overview"
                    icon={Boxes}
                    onClose={() => showDirectory(undefined)}
                    navigation={
                        <Link
                            to="/infrastructure"
                            hash="applications"
                            hashScrollIntoView={false}
                            aria-label="Open full page"
                            title="Open full page"
                            className="grid size-11 shrink-0 place-items-center rounded-lg text-primary-300 transition-colors hover:bg-primary-800 hover:text-primary-50 focus-visible:outline-2 focus-visible:outline-accent-300"
                        >
                            <ArrowUpRight size={20} aria-hidden="true" />
                        </Link>
                    }
                >
                    <Suspense fallback={<LoadingState label="Loading applications…" />}>
                        <MonitoredDirectory readings={r} />
                    </Suspense>
                </Inspector>
            )}
        </>
    );
}
