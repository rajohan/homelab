import { Link } from "@tanstack/react-router";
import { useState } from "react";

import type { OverviewReadings } from "./useOverviewReadings";

const colors = {
    healthy: "bg-emerald-300",
    unhealthy: "bg-rose-400",
    unknown: "bg-primary-500",
    stopped: "bg-amber-300",
};

// The segment under the pointer rises slightly out of its bar with a thin outline, and the
// others in the bar fade a little, without moving anything.
const segment =
    "relative min-w-0 transition first:rounded-l-xs last:rounded-r-xs group-has-hover/bar:opacity-55 hover:z-10 hover:-my-0.5 hover:rounded-xs hover:opacity-100 hover:ring-1 hover:ring-white/80 motion-reduce:transition-none";

/** Link each part of the monitored estate to its inventory, using one mark per resource for small inventories.
 * @returns Named health counts and accessible links for hosts, applications and probes.
 */
export function FleetCoverage({ readings: r }: { readonly readings: OverviewReadings }) {
    // What the pointer rests on is named in its row at once, not only in a delayed tooltip.
    const [pointed, setPointed] = useState<{
        readonly hash: string;
        readonly text: string;
    }>();
    const groups = [
        { label: "Hosts & guests", hash: "hosts", rows: r.hosts },
        { label: "Applications", hash: "applications", rows: r.apps },
        { label: "Service checks", hash: "services", rows: r.probes },
    ];
    return (
        <div aria-label="Monitoring coverage" className="grid min-w-0 gap-2">
            {groups.map(({ label, hash, rows }) => {
                const healthy = rows.filter((item) => item.state === "healthy").length;
                const summary =
                    rows.length > 0
                        ? `${healthy} of ${rows.length} healthy`
                        : "No current reading";
                const shown = pointed?.hash === hash ? pointed.text : undefined;
                return (
                    <Link
                        key={hash}
                        to="/infrastructure"
                        hash={hash}
                        title={summary}
                        aria-label={`${label}, ${summary}`}
                        className="group block min-w-0 rounded-sm py-0.5 focus-visible:outline-2 focus-visible:outline-accent-300"
                    >
                        <span className="mb-1 flex items-center justify-between gap-2 text-xs font-medium text-primary-200 group-hover:text-white">
                            <span className="shrink-0">{label}</span>
                            <span
                                className={`min-w-0 truncate tabular-nums ${shown ? "text-white" : ""}`}
                            >
                                {shown ??
                                    (rows.length > 0
                                        ? `${healthy} / ${rows.length}`
                                        : "No data")}
                            </span>
                        </span>
                        <span
                            aria-hidden="true"
                            className="group/bar flex h-1.5 w-full gap-px rounded-xs bg-primary-700/50 empty:hidden"
                            onMouseLeave={() => setPointed(undefined)}
                        >
                            {rows.length <= 96
                                ? rows.map((item) => (
                                      <span
                                          key={item.id}
                                          className={`flex-1 ${segment} ${colors[item.state]}`}
                                          title={`${item.name} · ${item.state}`}
                                          onMouseEnter={() =>
                                              setPointed({
                                                  hash,
                                                  text: `${item.name} · ${item.state}`,
                                              })
                                          }
                                      />
                                  ))
                                : (Object.keys(colors) as (keyof typeof colors)[]).map(
                                      (state) => {
                                          const count = rows.filter(
                                              (item) => item.state === state
                                          ).length;
                                          return (
                                              count > 0 && (
                                                  <span
                                                      key={state}
                                                      className={`${segment} ${colors[state]}`}
                                                      title={`${count} ${state}`}
                                                      onMouseEnter={() =>
                                                          setPointed({
                                                              hash,
                                                              text: `${count} ${state}`,
                                                          })
                                                      }
                                                      style={{
                                                          width: `${(100 * count) / rows.length}%`,
                                                      }}
                                                  />
                                              )
                                          );
                                      }
                                  )}
                        </span>
                    </Link>
                );
            })}
        </div>
    );
}
