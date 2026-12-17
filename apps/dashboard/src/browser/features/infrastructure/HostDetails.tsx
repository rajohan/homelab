import type {
    ApplicationMetric,
    InfrastructureHost,
    InfrastructureInventory,
} from "@homelab/contracts/infrastructure";
import {
    DetailSection,
    EmptyState,
    Inspector,
    Notice,
    SectionJumpMenu,
    Timestamp,
} from "@homelab/ui";
import { Gauge, History, Server } from "lucide-react";
import { useId, useRef, useState } from "react";

import { ResourceImpact } from "../maintenance/ResourceImpact";
import { resourceLabel } from "../operations/resourceLabel";
import { AskMira } from "../operator/AskMira";
import { ApplicationDetails } from "./ApplicationDetails";
import { AvailabilityReadings } from "./AvailabilityReadings";
import { HostHistory } from "./HostHistory";
import { hostInventorySections } from "./hostInventorySections";
import { HostReadings } from "./HostReadings";
import { HostResources } from "./HostResources";
import { ResourceStatus } from "./ResourceStatus";

/**
 * Open one host's resource details without expanding the inventory table or fetching all histories.
 * @returns A resource panel with navigation to the available sections.
 */
export function HostDetails({
    selected,
    inventory,
    onClose,
    stale = false,
}: {
    readonly selected: InfrastructureHost;
    readonly inventory: InfrastructureInventory | null | undefined;
    readonly stale?: boolean;
    readonly onClose: () => void;
}) {
    const prefix = useId();
    const scrollRef = useRef<HTMLElement>(null);
    const [application, setApplication] = useState<ApplicationMetric>();
    const latest = inventory?.hosts.find((item) => item.id === selected.id);
    const host = latest ?? selected;
    const scoped =
        latest && inventory
            ? hostInventorySections(latest, inventory, prefix)
            : undefined;
    const kind = {
        node: "Proxmox node",
        host: "Physical host",
        vm: "Virtual machine",
        container: "Container",
    }[host.kind];
    const title = resourceLabel(host.name);
    const node = resourceLabel(host.node);
    const identity = [kind, host.guestId, node === title ? undefined : node]
        .filter(Boolean)
        .join(" · ");
    return (
        <Inspector
            compactTitle="Host"
            icon={Server}
            title={title}
            titleAccessory={
                <ResourceStatus state={stale || !latest ? "unknown" : host.state} />
            }
            description={identity}
            contentRef={scrollRef}
            navigation={
                <>
                    <AskMira
                        subject={{
                            kind: "host",
                            id: host.id,
                            name: title,
                            host: host.host,
                            at: inventory?.capturedAt,
                            status: stale || !latest ? "unknown" : host.state,
                        }}
                    />
                    {scoped && (
                        <SectionJumpMenu
                            label="Jump to host section"
                            scrollRef={scrollRef}
                            sections={Object.values(scoped.sections).filter(
                                (section) => section.visible
                            )}
                        />
                    )}
                </>
            }
            onClose={onClose}
        >
            {scoped && inventory ? (
                <div className="space-y-5">
                    {stale && (
                        <Notice tone="warning">
                            Last observation <Timestamp value={inventory.capturedAt} /> ·
                            Current readings unavailable
                        </Notice>
                    )}
                    <DetailSection
                        icon={Gauge}
                        title="Resource usage"
                        anchor={scoped.sections.usage.value}
                    >
                        <HostReadings
                            detailed
                            host={host}
                            filesystems={inventory.filesystems}
                            stale={stale}
                        />
                    </DetailSection>
                    <HostHistory
                        host={host}
                        inventory={inventory}
                        anchor={scoped.sections.history.value}
                    />
                    <DetailSection
                        icon={History}
                        title="Availability"
                        anchor={scoped.sections.availability.value}
                    >
                        <AvailabilityReadings kind="host" id={host.id} />
                    </DetailSection>
                    <ResourceImpact
                        target={{ kind: "host", id: host.id }}
                        anchor={scoped.sections.impact.value}
                    />
                    <HostResources
                        scoped={scoped}
                        host={host}
                        inventory={inventory}
                        stale={stale}
                        onSelectApplication={setApplication}
                    />
                </div>
            ) : (
                <EmptyState
                    icon={Server}
                    title="Host not present in the latest inventory"
                />
            )}
            {application && (
                <ApplicationDetails
                    application={application}
                    applications={inventory?.applications ?? []}
                    capturedAt={inventory?.capturedAt}
                    cores={latest?.cores ?? null}
                    stale={stale}
                    onClose={() => setApplication(undefined)}
                />
            )}
        </Inspector>
    );
}
