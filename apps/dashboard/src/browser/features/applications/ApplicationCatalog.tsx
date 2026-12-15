import type { InfrastructureInventory } from "@homelab/contracts/infrastructure";
import {
    EmptyState,
    formatMetric,
    GroupedDirectory,
    Inspector,
    Notice,
    QueryStatus,
    SearchInput,
    SectionPanel,
    SortControl,
    SummaryStrip,
    useInventorySort,
} from "@homelab/ui";
import { Boxes } from "lucide-react";
import { type ReactNode, useState } from "react";

import { ApplicationReadings } from "../infrastructure/ApplicationReadings";
import { resourceStateLabels } from "../infrastructure/resourceStateLabels";
import { ResourceStatus } from "../infrastructure/ResourceStatus";
import { useInfrastructureSelection } from "../infrastructure/useInfrastructureSelection";
import { resourceLabel } from "../operations/resourceLabel";
import { ApplicationActions } from "./ApplicationActions";
import { applicationDirectory } from "./applicationDirectory";
import { ApplicationInspector } from "./ApplicationInspector";
import { ApplicationStatus } from "./ApplicationStatus";
import { ContainerActions } from "./ContainerActions";
import { useApplicationControl } from "./useApplicationControl";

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
    const rows = term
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
    const allEntries = Map.groupBy(entries, (row) => projectKey(row.host, row.project));
    const groups = new Map<
        string,
        { label: string; detail: string; action?: ReactNode; total: number }
    >();
    for (const row of ordered)
        groups.set(projectKey(row.host, row.project), {
            label: resourceLabel(row.project) || "No project reported",
            detail: resourceLabel(row.host),
            total: allEntries.get(projectKey(row.host, row.project))?.length ?? 0,
        });
    for (const project of control.projects) {
        const key = projectKey(project.host, project.name);
        if (groups.has(key) || matches(project.host + " " + project.name))
            groups.set(key, {
                label: resourceLabel(project.name),
                detail: resourceLabel(project.host),
                total: allEntries.get(key)?.length ?? 0,
                action: (
                    <ApplicationActions
                        host={project.host}
                        selection={{ kind: "project", target: project.name }}
                        revision={project.revision}
                        name={`project ${project.name} on ${project.host}`}
                        states={(members.get(key) ?? []).map((row) => row.state)}
                        disabled={!control.available(project.host)}
                    />
                ),
            });
    }
    const monitored = inventory?.applications;
    const managed = control.query.data?.inventory;
    const healthy = stale
        ? "—"
        : monitored?.filter((item) => item.state === "healthy").length;
    return (
        <SectionPanel
            title="Applications"
            icon={Boxes}
            order={<SortControl label="applications" {...sort} />}
        >
            {(monitored || managed) && (
                <SummaryStrip
                    label="Application inventory"
                    items={[
                        {
                            label: "Healthy / monitored",
                            value: monitored ? `${healthy} / ${monitored.length}` : "—",
                        },
                        {
                            label: "Managed containers",
                            value: managed ? control.containers.length : "—",
                        },
                        {
                            label: "Compose projects",
                            value: managed ? control.projects.length : "—",
                        },
                        {
                            label: "Managed hosts",
                            value: managed ? control.hosts.length : "—",
                        },
                    ]}
                />
            )}
            <SearchInput
                value={search}
                onChange={setSearch}
                label="Search applications, images, projects or hosts"
                clearLabel="Clear application search"
                placeholder="Search applications…"
            />
            <QueryStatus query={control.query} label="Loading application inventory…" />
            {control.query.data && !control.query.data.configured && (
                <p className="text-sm text-primary-400">
                    Container control is not configured.
                </p>
            )}
            {control.query.data?.configured &&
                (!control.ready || control.hosts.some((host) => !host.available)) && (
                    <Notice tone="warning">
                        Container controls are unavailable on hosts without a fresh worker
                        observation.
                    </Notice>
                )}
            <GroupedDirectory
                triggerPrefix="inspect-application"
                ordered
                items={ordered}
                group={(row) => projectKey(row.host, row.project)}
                groupInfo={groups}
                getKey={(row) => row.id}
                name={(row) => resourceLabel(row.name)}
                detail={(row) => (
                    <>
                        {row.container && (
                            <span className="block truncate" title={row.container.image}>
                                {row.container.image.split("@")[0]}
                            </span>
                        )}
                        {row.metric ? (
                            <span>
                                {
                                    resourceStateLabels[
                                        stale ? "unknown" : row.metric.state
                                    ]
                                }{" "}
                                · Restarts{" "}
                                {formatMetric(stale ? null : row.metric.restarts)}
                            </span>
                        ) : (
                            row.container?.containerName
                        )}
                    </>
                )}
                status={(row) =>
                    row.metric ? (
                        <ResourceStatus
                            marker
                            state={stale ? "unknown" : row.metric.state}
                        />
                    ) : (
                        row.container && (
                            <ApplicationStatus
                                available={control.available(row.host)}
                                state={row.container.state}
                                health={row.container.health}
                            />
                        )
                    )
                }
                readings={(row) =>
                    row.metric ? (
                        <ApplicationReadings
                            application={row.metric}
                            stale={stale}
                            cores={cores.get(row.host) ?? null}
                        />
                    ) : (
                        <span className="text-xs text-primary-400">
                            No monitoring observation
                        </span>
                    )
                }
                actions={(row) =>
                    row.container && (
                        <ContainerActions
                            container={row.container}
                            available={control.available(row.host)}
                        />
                    )
                }
                onSelect={(row) => selection.select(row.id)}
            />
            {groups.size === 0 && control.query.isSuccess && (managed || monitored) && (
                <EmptyState
                    icon={Boxes}
                    title={
                        search ? "No matching applications" : "No applications reported"
                    }
                />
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
        </SectionPanel>
    );
}
