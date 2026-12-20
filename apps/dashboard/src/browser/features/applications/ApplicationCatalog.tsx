import type { InfrastructureInventory } from "@homelab/contracts/infrastructure";
import {
    EmptyState,
    Inspector,
    InventoryToolbar,
    Notice,
    QueryStatus,
    SortControl,
    useInventorySort,
} from "@homelab/ui";
import {
    Box,
    Boxes,
    CheckCircle2,
    Cpu,
    Layers,
    Server,
    TriangleAlert,
} from "lucide-react";
import { useState } from "react";

import { useInfrastructureSelection } from "../infrastructure/useInfrastructureSelection";
import { InventoryFilters } from "../operations/InventoryFilters";
import { resourceLabel } from "../operations/resourceLabel";
import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { ApplicationActions } from "./ApplicationActions";
import { applicationDirectory, containerNeedsAttention } from "./applicationDirectory";
import { ApplicationInspector } from "./ApplicationInspector";
import { ApplicationRow } from "./ApplicationRow";
import { useApplicationControl } from "./useApplicationControl";

type Scope = "all" | "attention" | "native" | "managed";
const projectKey = (host: string, project: string) => JSON.stringify([host, project]);

/** Present monitored services, managed containers and Compose projects in one searchable directory.
 * @returns Resource measurements, inspection and the controls reported by each worker.
 */
export function ApplicationCatalog({
    inventory,
    stale,
}: {
    readonly inventory: InfrastructureInventory | null | undefined;
    readonly stale: boolean;
}) {
    const control = useApplicationControl();
    const [search, setSearch] = useState("");
    const selection = useInfrastructureSelection("application");
    const entries = applicationDirectory(
        inventory?.applications ?? [],
        control.containers
    );
    // A container-only row gains a monitoring identity when the second inventory arrives.
    const active = entries.find(
        (entry) =>
            entry.id === selection.id ||
            (entry.container && "container:" + entry.container.id === selection.id)
    );
    const term = search.trim().toLowerCase();
    const matches = (value: string) => !term || value.toLowerCase().includes(term);
    const [scope, setScope] = useState<Scope>("all");
    const results = term
        ? entries.filter((row) =>
              matches(
                  [
                      row.name,
                      row.host,
                      row.project,
                      row.container?.containerName,
                      row.container?.image,
                  ].join(" ")
              )
          )
        : entries;
    const attention = results.filter(
        (row) =>
            (row.metric && !stale && row.metric.state !== "healthy") ||
            (row.container &&
                containerNeedsAttention(row.container, control.available(row.host)))
    );
    const scopes = {
        all: results,
        attention,
        native: results.filter((row) => row.metric?.resourceSource === "native"),
        managed: results.filter((row) => row.container),
    };
    const rows = scopes[scope];
    const members = Map.groupBy(control.containers, (row) =>
        projectKey(row.host, row.project)
    );
    const cores = new Map(inventory?.hosts.map((row) => [row.host, row.cores]));
    const { ordered, control: sort } = useInventorySort(rows, [
        {
            label: "Project",
            value: (row) => [row.project, row.host, row.name].join(" / "),
        },
        { label: "Application", value: (row) => row.name },
        { label: "Host", value: (row) => row.host },
        {
            label: "Monitoring health",
            value: (row) => (stale ? null : row.metric?.state),
        },
        {
            label: "Container status",
            value: (row) =>
                control.available(row.host)
                    ? (row.container?.health ?? row.container?.state)
                    : null,
        },
        {
            label: "CPU",
            value: (row) => (stale ? null : row.metric?.resources?.cpuPercent),
        },
        {
            label: "Memory",
            value: (row) => (stale ? null : row.metric?.resources?.memoryUsed),
        },
        { label: "Restarts", value: (row) => (stale ? null : row.metric?.restarts) },
        { label: "Image", value: (row) => row.container?.image },
        {
            label: "Project size",
            value: (row) => members.get(projectKey(row.host, row.project))?.length,
        },
    ]);
    const grouped = Map.groupBy(ordered, (row) => projectKey(row.host, row.project));
    const allEntries = Map.groupBy(entries, (row) => projectKey(row.host, row.project));
    const projects = new Map(
        control.projects.map((project) => [
            projectKey(project.host, project.name),
            project,
        ])
    );
    // A project can have no matching service (or no monitoring data) and still offer controls.
    if (scope === "managed" || scope === "all") {
        for (const [key, project] of projects)
            if (!grouped.has(key) && matches(project.host + " " + project.name))
                grouped.set(key, []);
    }
    const monitored = inventory?.applications;
    const managed = control.query.data?.inventory;
    const healthy = stale
        ? "—"
        : monitored?.filter((item) => item.state === "healthy").length;
    return (
        <>
            <InventoryToolbar
                title="Applications"
                icon={Boxes}
                order={<SortControl label="applications" {...sort} />}
                search={
                    <ViewSearch
                        views={{
                            section: "applications",
                            order: sort,
                            choices: {
                                scope: choice(
                                    scope,
                                    ["all", "attention", "native", "managed"],
                                    setScope
                                ),
                            },
                        }}
                        value={search}
                        onChange={setSearch}
                        label="Search applications, images, projects or hosts"
                        clearLabel="Clear application search"
                        placeholder="Search apps…"
                    />
                }
            >
                {(monitored || managed) && (
                    <>
                        <InventoryFilters<Scope>
                            label="Application scope"
                            value={scope}
                            onChange={setScope}
                            items={[
                                {
                                    id: "all",
                                    label: "All apps",
                                    icon: Boxes,
                                    count: results.length,
                                },
                                {
                                    id: "attention",
                                    label: "Attention",
                                    icon: TriangleAlert,
                                    tone: "warning",
                                    count:
                                        !stale || control.ready ? attention.length : null,
                                },
                                {
                                    id: "native",
                                    label: "Native",
                                    icon: Cpu,
                                    count: monitored ? scopes.native.length : null,
                                },
                                {
                                    id: "managed",
                                    label: "Managed",
                                    icon: Box,
                                    count: managed ? scopes.managed.length : null,
                                },
                            ]}
                        />
                        <div className="flex flex-wrap items-center gap-x-5 gap-y-2 text-xs text-primary-400 tabular-nums">
                            {monitored && (
                                <span className="inline-flex items-center gap-1.5">
                                    <CheckCircle2 size={14} aria-hidden="true" />
                                    Monitored · {healthy} of {monitored.length} healthy
                                </span>
                            )}
                            {managed && (
                                <>
                                    <span className="inline-flex items-center gap-1.5">
                                        <Layers size={14} aria-hidden="true" />
                                        {control.projects.length}{" "}
                                        {control.projects.length === 1
                                            ? "Compose project"
                                            : "Compose projects"}
                                    </span>
                                    <span className="inline-flex items-center gap-1.5">
                                        <Server size={14} aria-hidden="true" />
                                        {control.hosts.length} managed{" "}
                                        {control.hosts.length === 1 ? "host" : "hosts"}
                                    </span>
                                </>
                            )}
                        </div>
                    </>
                )}
                <QueryStatus
                    query={control.query}
                    label="Loading application inventory…"
                />
                {control.query.data && !control.query.data.configured && (
                    <p className="text-sm text-primary-400">
                        Container control is not configured.
                    </p>
                )}
                {control.query.data?.configured &&
                    (!control.ready || control.hosts.some((host) => !host.available)) && (
                        <Notice tone="warning">
                            Container controls are unavailable on hosts without a fresh
                            worker observation.
                        </Notice>
                    )}
            </InventoryToolbar>
            <div className="@container/directory">
                {[...grouped].map(([key, items]) => {
                    const project = projects.get(key);
                    const name =
                        resourceLabel(project?.name ?? items[0]?.project) ||
                        "No project reported";
                    const host = resourceLabel(project?.host ?? items[0]?.host);
                    const total = allEntries.get(key)?.length ?? 0;
                    return (
                        <section key={key} aria-label={[name, host].join(" · ")}>
                            <div className="resource-subheading justify-between">
                                <Layers aria-hidden="true" size={17} />
                                <h3 className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-2 gap-y-0.5">
                                    <span>{name}</span>
                                    <span className="text-xs font-normal text-primary-400 tabular-nums">
                                        {host} ·{" "}
                                        {items.length < total
                                            ? [items.length, "of", total].join(" ")
                                            : total}
                                    </span>
                                </h3>
                                {project && (
                                    <ApplicationActions
                                        host={project.host}
                                        selection={{
                                            kind: "project",
                                            target: project.name,
                                        }}
                                        revision={project.revision}
                                        name={
                                            "project " +
                                            project.name +
                                            " on " +
                                            project.host
                                        }
                                        states={(members.get(key) ?? []).map(
                                            (row) => row.state
                                        )}
                                        disabled={!control.available(project.host)}
                                    />
                                )}
                            </div>
                            {items.length > 0 && (
                                <ul className="divide-y divide-white/9">
                                    {items.map((entry) => (
                                        <li key={entry.id}>
                                            <ApplicationRow
                                                entry={entry}
                                                stale={stale}
                                                available={control.available(entry.host)}
                                                cores={cores.get(entry.host) ?? null}
                                                onSelect={() =>
                                                    selection.select(entry.id)
                                                }
                                            />
                                        </li>
                                    ))}
                                </ul>
                            )}
                        </section>
                    );
                })}
            </div>
            {grouped.size === 0 && control.query.isSuccess && (managed || monitored) && (
                <div className="p-4 sm:p-5">
                    <EmptyState
                        icon={Boxes}
                        title={
                            term || scope !== "all"
                                ? "No matching applications"
                                : "No applications reported"
                        }
                    />
                </div>
            )}
            {selection.id && !active && (
                <Inspector title="Application details" onClose={selection.close}>
                    <QueryStatus
                        query={control.query}
                        label="Loading application inventory…"
                    />
                    {control.query.isSuccess && (
                        <EmptyState message="This application is no longer in the inventory." />
                    )}
                </Inspector>
            )}
            {active && (
                <ApplicationInspector
                    key={selection.id}
                    entry={active}
                    capturedAt={inventory?.capturedAt}
                    cores={cores.get(active.host) ?? null}
                    stale={stale}
                    available={control.available(active.host)}
                    logsAvailable={control.logsAvailable(active.host)}
                    onClose={selection.close}
                />
            )}
        </>
    );
}
