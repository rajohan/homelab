import { DetailSection, EmptyState, Inspector, SectionJumpMenu } from "@homelab/ui";
import { Boxes, History } from "lucide-react";
import { useId, useRef } from "react";

import { ApplicationHistory } from "../infrastructure/ApplicationHistory";
import { ApplicationMeasurements } from "../infrastructure/ApplicationMeasurements";
import { AvailabilityReadings } from "../infrastructure/AvailabilityReadings";
import { ResourceHistorySection } from "../infrastructure/ResourceHistorySection";
import { resourceSections } from "../infrastructure/resourceSections";
import { useHistoryRange } from "../infrastructure/useInfrastructure";
import { ResourceImpact } from "../maintenance/ResourceImpact";
import { resourceLabel } from "../operations/resourceLabel";
import { AskMira } from "../operator/AskMira";
import type { ApplicationEntry } from "./applicationDirectory";
import { ApplicationHealth } from "./ApplicationHealth";
import { ApplicationLogs } from "./ApplicationLogs";
import { ApplicationMetadata } from "./ApplicationMetadata";
import { ApplicationStatus } from "./ApplicationStatus";
import { ContainerActions } from "./ContainerActions";

/**
 * Inspect selected safe metadata and request logs when the log section is reached.
 * @returns A bounded detail view preserving the live container identity.
 */
export function ApplicationInspector({
    entry,
    capturedAt,
    cores,
    stale,
    logsAvailable,
    available,
    onClose,
}: {
    readonly entry: ApplicationEntry;
    readonly capturedAt: string | undefined;
    readonly cores: number | null;
    readonly stale: boolean;
    readonly logsAvailable: boolean;
    readonly available: boolean;
    readonly onClose: () => void;
}) {
    const prefix = useId();
    const history = useHistoryRange();
    const scrollRef = useRef<HTMLElement>(null);
    const { metric, container } = entry;
    const sections = [
        ...(metric ? Object.values(resourceSections(prefix)) : []),
        ...(container
            ? [
                  { value: prefix + "-details", label: "Container" },
                  { value: prefix + "-ports", label: "Published ports" },
                  { value: prefix + "-mounts", label: "Mounts" },
              ]
            : []),
        ...(container && logsAvailable
            ? [{ value: prefix + "-logs", label: "Application logs" }]
            : []),
    ];
    return (
        <Inspector
            compactTitle="App"
            title={resourceLabel(entry.name)}
            titleAccessory={
                <ApplicationHealth entry={entry} stale={stale} available={available} />
            }
            description={[
                resourceLabel(entry.host),
                resourceLabel(entry.project),
                !metric && container?.containerName,
            ]
                .filter(Boolean)
                .join(" · ")}
            onClose={onClose}
            icon={Boxes}
            contentRef={scrollRef}
            navigation={
                <>
                    <AskMira
                        subject={{
                            kind: "application",
                            id: metric?.id ?? entry.id,
                            range:
                                metric && capturedAt && history.configured
                                    ? history.range
                                    : undefined,
                            name: entry.name,
                            host: entry.host,
                            at: capturedAt,
                            status: stale ? "unknown" : metric?.state,
                        }}
                    />
                    {sections.length > 0 && (
                        <SectionJumpMenu
                            label="Jump to application section"
                            scrollRef={scrollRef}
                            sections={sections}
                        />
                    )}
                </>
            }
        >
            <div className="space-y-4">
                {!metric && !container && (
                    <EmptyState
                        icon={Boxes}
                        title="Application not present in the latest inventory"
                    />
                )}
                {metric && capturedAt && (
                    <>
                        <ApplicationMeasurements
                            application={metric}
                            capturedAt={capturedAt}
                            cores={cores}
                            stale={stale}
                            prefix={prefix}
                        />
                        <ResourceHistorySection
                            anchor={prefix + "-history"}
                            history={history}
                        >
                            <ApplicationHistory
                                id={metric.id}
                                name={metric.name}
                                range={history.range}
                            />
                        </ResourceHistorySection>
                    </>
                )}
                {metric && (
                    <DetailSection
                        icon={History}
                        title="Availability"
                        anchor={prefix + "-availability"}
                    >
                        <AvailabilityReadings kind="application" id={metric.id} />
                    </DetailSection>
                )}
                {metric && (
                    <ResourceImpact
                        target={{ kind: "application", id: metric.id }}
                        anchor={prefix + "-impact"}
                    />
                )}
                {container && (
                    <ApplicationMetadata
                        application={container}
                        prefix={prefix}
                        status={
                            <ApplicationStatus
                                state={container.state}
                                health={container.health}
                                available={available}
                            />
                        }
                        actions={
                            <ContainerActions
                                container={container}
                                available={available}
                            />
                        }
                    />
                )}
                {container && logsAvailable && (
                    <ApplicationLogs application={container} anchor={prefix + "-logs"} />
                )}
            </div>
        </Inspector>
    );
}
