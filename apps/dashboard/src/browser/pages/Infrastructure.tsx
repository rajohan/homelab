import { Card, ErrorNotice, LoadingState, PageHeader } from "@homelab/ui";
import { Server } from "lucide-react";

import { InfrastructureOverview } from "../features/infrastructure/InfrastructureOverview";
import { useInfrastructure } from "../features/infrastructure/useInfrastructure";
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
            {query.isPending ? (
                <LoadingState label="Loading infrastructure…" />
            ) : (
                <InfrastructureOverview
                    inventory={inventory}
                    stale={stale}
                    notice={
                        query.isError ? (
                            <ErrorNotice error={query.error} />
                        ) : (
                            !inventory && (
                                <Card>
                                    <p className="text-sm text-primary-400">
                                        {configured
                                            ? "Waiting for the first inventory from the monitoring endpoint."
                                            : "No infrastructure inventory is available."}
                                    </p>
                                </Card>
                            )
                        )
                    }
                />
            )}
        </>
    );
}
