import type { ApplicationMetric } from "@homelab/contracts/infrastructure";
import {
    DetailEntry,
    DetailFacts,
    DetailList,
    formatMetric,
    OpenArrow,
    SearchInput,
} from "@homelab/ui";
import { Boxes } from "lucide-react";
import { useState } from "react";

import { resourceLabel } from "../operations/resourceLabel";
import { ResourceStatus } from "./ResourceStatus";

/** Show the applications on one host with the service identity and readings together.
 * @returns Searchable, sortable services and access to their own historical charts.
 */
export function HostApplications({
    applications,
    onSelect,
    anchor,
    stale,
}: {
    readonly anchor: string;
    readonly onSelect: (application: ApplicationMetric) => void;
    readonly applications: readonly ApplicationMetric[];
    readonly stale: boolean;
}) {
    const [search, setSearch] = useState("");
    const rows = applications
        .filter((row) =>
            `${row.name} ${row.project} ${row.host}`
                .toLowerCase()
                .includes(search.toLowerCase())
        )
        .toSorted(
            (a, b) => a.project.localeCompare(b.project) || a.name.localeCompare(b.name)
        );
    return (
        <DetailList
            icon={Boxes}
            title="Applications"
            anchor={anchor}
            rows={rows}
            getKey={(row) => row.id}
            empty={
                applications.length > 0
                    ? "No applications match this search."
                    : "No applications reported on this host."
            }
            actions={
                <SearchInput
                    label="Search host applications"
                    clearLabel="Clear application search"
                    placeholder="Search applications…"
                    value={search}
                    onChange={setSearch}
                />
            }
            defaultField="Project"
            sorts={[
                { label: "Application", value: (row) => row.name },
                { label: "Project", value: (row) => row.project },
                { label: "Status", value: (row) => row.state },
                { label: "CPU", value: (row) => row.resources?.cpuPercent },
                { label: "Memory", value: (row) => row.resources?.memoryUsed },
                { label: "Restarts", value: (row) => row.restarts },
            ]}
            render={(row) => (
                <DetailEntry
                    name={
                        <button
                            type="button"
                            aria-label={`Inspect ${resourceLabel(row.name)}`}
                            onClick={() => onSelect(row)}
                            className="arrow-link min-h-8 max-w-full rounded text-left text-pretty wrap-anywhere text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                        >
                            {resourceLabel(row.name)}
                            <OpenArrow />
                        </button>
                    }
                    description={[row.project, row.host]
                        .filter(Boolean)
                        .map((part) => resourceLabel(part))
                        .join(" · ")}
                    accessory={<ResourceStatus state={stale ? "unknown" : row.state} />}
                >
                    <DetailFacts
                        items={[
                            {
                                label: "CPU",
                                value: formatMetric(row.resources?.cpuPercent, "percent"),
                            },
                            {
                                label: "Memory",
                                value: `${formatMetric(row.resources?.memoryUsed, "bytes")} / ${formatMetric(row.resources?.memoryCapacity, "bytes")}`,
                            },
                            { label: "Restarts", value: formatMetric(row.restarts) },
                        ]}
                    />
                </DetailEntry>
            )}
        />
    );
}
