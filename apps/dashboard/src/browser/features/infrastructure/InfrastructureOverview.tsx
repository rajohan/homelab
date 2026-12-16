import type { InfrastructureInventory } from "@homelab/contracts/infrastructure";
import { EmptyState, Inspector, SectionViews } from "@homelab/ui";
import type { ReactNode } from "react";

import { ApplicationCatalog } from "../applications/ApplicationCatalog";
import { AvailabilityBrowser } from "./AvailabilityBrowser";
import { HostDetails } from "./HostDetails";
import { HostInventory } from "./HostInventory";
import { PowerInventory } from "./PowerInventory";
import { ServiceInventory } from "./ServiceInventory";
import { StorageInventory } from "./StorageInventory";
import { useInfrastructureSelection } from "./useInfrastructureSelection";

/**
 * Present one coherent infrastructure snapshot with resource summaries and scoped details.
 * @returns Read-only host, storage, application and service visibility.
 */
export function InfrastructureOverview({
    inventory,
    stale,
    notice,
}: {
    readonly notice?: ReactNode;
    readonly stale: boolean;
    readonly inventory: InfrastructureInventory | null | undefined;
}) {
    const host = useInfrastructureSelection("host");
    const selected = inventory?.hosts.find((item) => item.id === host.id);
    return (
        <SectionViews
            label="Infrastructure sections"
            defaultSection={
                host.section ?? (inventory === null ? "applications" : "hosts")
            }
            notice={notice && <div className="pb-3">{notice}</div>}
            sections={[
                {
                    id: "hosts",
                    list: true,
                    label: "Hosts and guests",
                    content: inventory && (
                        <>
                            <HostInventory
                                stale={stale}
                                hosts={inventory.hosts}
                                filesystems={inventory.filesystems}
                                onSelect={(row) => host.select(row.id)}
                            />
                            {selected ? (
                                <HostDetails
                                    key={selected.id}
                                    selected={selected}
                                    stale={stale}
                                    inventory={inventory}
                                    onClose={host.close}
                                />
                            ) : (
                                host.id && (
                                    <Inspector title="Host details" onClose={host.close}>
                                        <EmptyState message="This host is no longer in the inventory." />
                                    </Inspector>
                                )
                            )}
                        </>
                    ),
                },
                {
                    id: "storage",
                    list: true,
                    label: "Storage",
                    content: inventory && (
                        <StorageInventory
                            stale={stale}
                            pools={inventory.storage}
                            disks={inventory.diskHealth}
                        />
                    ),
                },
                ...(!inventory || inventory.power.length > 0
                    ? [
                          {
                              id: "power",
                              list: !inventory,
                              label: "Power",
                              content: inventory && (
                                  <PowerInventory units={inventory.power} stale={stale} />
                              ),
                          },
                      ]
                    : []),
                {
                    id: "applications",
                    list: true,
                    label: "Applications",
                    content: <ApplicationCatalog inventory={inventory} stale={stale} />,
                },
                {
                    id: "services",
                    list: true,
                    label: "Service checks",
                    content: inventory && (
                        <ServiceInventory
                            services={inventory.services}
                            capturedAt={inventory.capturedAt}
                            stale={stale}
                        />
                    ),
                },
                {
                    id: "availability",
                    list: true,
                    label: "Availability",
                    content: inventory && <AvailabilityBrowser inventory={inventory} />,
                },
            ]}
        />
    );
}
