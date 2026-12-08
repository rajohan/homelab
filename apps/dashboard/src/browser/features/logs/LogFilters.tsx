import type { LogSource } from "@homelab/contracts/logs";
import { Select, TimeRangeSelect } from "@homelab/ui";
import { Gauge, Layers, Server } from "lucide-react";

import { type LogLocation, logRanges, logSeverities } from "./logLocation";

const severityLabels = {
    all: "All levels",
    warnings: "Warnings and errors",
    errors: "Errors",
};

/**
 * Choose which hosts, services, levels and time range the Logs page reads.
 * @returns Compact controls whose service choices follow the selected host.
 */
export function LogFilters({
    location,
    sources,
    onChange,
}: {
    readonly location: LogLocation;
    readonly sources: readonly LogSource[];
    readonly onChange: (change: Partial<LogLocation>) => void;
}) {
    const hosts = [...new Set(sources.map((source) => source.host))];
    const services = [
        ...new Set(
            sources
                .filter((source) => !location.host || source.host === location.host)
                .map((source) => source.service)
        ),
    ].toSorted((left, right) => left.localeCompare(right));
    return (
        <fieldset
            className="flex max-w-full min-w-0 flex-wrap items-center gap-2"
            aria-label="Log filters"
        >
            <Select
                compact
                icon={Server}
                label="Host"
                value={location.host ?? ""}
                onChange={(host) =>
                    onChange({ host: host || undefined, service: undefined })
                }
                options={[
                    { value: "", label: "All hosts" },
                    ...hosts.map((host) => ({ value: host, label: host })),
                    ...(location.host && !hosts.includes(location.host)
                        ? [{ value: location.host, label: location.host }]
                        : []),
                ]}
            />
            <Select
                compact
                icon={Layers}
                label="Service"
                value={location.service ?? ""}
                onChange={(service) => onChange({ service: service || undefined })}
                options={[
                    { value: "", label: "All services" },
                    ...services.map((service) => ({ value: service, label: service })),
                    ...(location.service && !services.includes(location.service)
                        ? [{ value: location.service, label: location.service }]
                        : []),
                ]}
            />
            <Select
                compact
                icon={Gauge}
                label="Level"
                value={location.severity ?? "all"}
                onChange={(severity) =>
                    onChange({ severity: severity === "all" ? undefined : severity })
                }
                options={logSeverities.map((severity) => ({
                    value: severity,
                    label: severityLabels[severity],
                }))}
            />
            <TimeRangeSelect
                ranges={logRanges}
                value={location.range ?? "24h"}
                onChange={(range) =>
                    onChange({ range: range === "24h" ? undefined : range })
                }
            />
        </fieldset>
    );
}
