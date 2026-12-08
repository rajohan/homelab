import type {
    InfrastructureHost,
    InfrastructureInventory,
} from "@homelab/contracts/infrastructure";
import { PageSections } from "@homelab/ui";
import { useState } from "react";

import { ApplicationCatalog } from "../applications/ApplicationCatalog";
import { AvailabilityBrowser } from "./AvailabilityBrowser";
import { HostDetails } from "./HostDetails";
import { HostInventory } from "./HostInventory";
import { PowerInventory } from "./PowerInventory";
import { ServiceInventory } from "./ServiceInventory";
import { StorageInventory } from "./StorageInventory";

/**
 * Present one coherent infrastructure snapshot with resource summaries and scoped details.
 * @returns Read-only host, storage, application and service visibility.
 */
export function InfrastructureOverview({
    inventory,
    loading,
    stale,
}: {
    readonly stale: boolean;
    readonly inventory: InfrastructureInventory | null | undefined;
    readonly loading: boolean;
}) {
    const [selected, setSelected] = useState<InfrastructureHost>();
    return (
        <div className="space-y-5">
            <PageSections
                label="Infrastructure sections"
                sections={[
                    ...(inventory
                        ? [
                              {
                                  id: "hosts",

                                  label: "Hosts and guests",
                                  content: (
                                      <HostInventory
                                          stale={stale}
                                          hosts={inventory.hosts}
                                          filesystems={inventory.filesystems}
                                          onSelect={setSelected}
                                      />
                                  ),
                              },
                              {
                                  id: "storage",
                                  label: "Storage",
                                  content: (
                                      <StorageInventory
                                          pools={inventory.storage}
                                          disks={inventory.diskHealth}
                                      />
                                  ),
                              },
                              ...(inventory.power.length > 0
                                  ? [
                                        {
                                            id: "power",
                                            label: "Power",
                                            content: (
                                                <PowerInventory
                                                    units={inventory.power}
                                                    stale={stale}
                                                />
                                            ),
                                        },
                                    ]
                                  : []),
                          ]
                        : []),
                    {
                        id: "applications",

                        label: "Applications",
                        content: (
                            <ApplicationCatalog
                                inventory={inventory}
                                stale={stale}
                                loading={loading}
                            />
                        ),
                    },
                    ...(inventory
                        ? [
                              {
                                  id: "services",

                                  label: "Services and probes",
                                  content: (
                                      <ServiceInventory
                                          services={inventory.services}
                                          stale={stale}
                                      />
                                  ),
                              },
                              {
                                  id: "availability",
                                  label: "Availability",
                                  content: <AvailabilityBrowser inventory={inventory} />,
                              },
                          ]
                        : []),
                ]}
            />
            {selected && (
                <HostDetails
                    key={selected.id}
                    selected={selected}
                    stale={stale}
                    inventory={inventory}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </div>
    );
}
