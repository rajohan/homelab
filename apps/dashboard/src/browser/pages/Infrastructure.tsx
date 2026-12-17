import {
    EmptyState,
    LoadingState,
    PageHeader,
    readFailed,
    RetryNotice,
} from "@homelab/ui";
import { Server } from "lucide-react";

import { InfrastructureOverview } from "../features/infrastructure/InfrastructureOverview";
import { useInfrastructure } from "../features/infrastructure/useInfrastructure";
import { AutomationLink } from "../features/mira/AutomationLink";
import { ObservationBadge } from "../features/operations/ObservationBadge";

/**
 * Show the read-only infrastructure integration without coupling it to authentication.
 * @returns The current read-only inventory with loading, freshness and failure states.
 */
export function Infrastructure() {
    const { query, inventory, stale, configured } = useInfrastructure();
    return (
        <>
            <PageHeader
                actions={
                    <AutomationLink
                        sections={{
                            applications: "application_unhealthy",
                            storage: "storage_threshold",
                        }}
                    />
                }
                icon={Server}
                title="Infrastructure"
                accessory={
                    query.isSuccess && (
                        <ObservationBadge
                            configured={configured}
                            unconfiguredLabel="Metrics not configured"
                            available={Boolean(inventory)}
                            stale={stale}
                        />
                    )
                }
            />
            {query.isPending && !readFailed(query) ? (
                <LoadingState
                    label="Loading infrastructure…"
                    className="min-h-[min(10rem,30dvh)]"
                />
            ) : (
                <InfrastructureOverview
                    inventory={inventory}
                    stale={stale}
                    notice={
                        readFailed(query) ? (
                            <RetryNotice query={query} source="Infrastructure metrics" />
                        ) : (
                            !inventory && (
                                <EmptyState
                                    message={
                                        configured
                                            ? "Waiting for the first inventory from the monitoring endpoint."
                                            : "No infrastructure inventory is available."
                                    }
                                />
                            )
                        )
                    }
                />
            )}
        </>
    );
}
