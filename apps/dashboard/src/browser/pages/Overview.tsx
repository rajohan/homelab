import { PageHeader } from "@homelab/ui";
import { LayoutDashboard } from "lucide-react";

import { OperationsOverview } from "../features/overview/OperationsOverview";
import { OverviewClock } from "../features/overview/OverviewClock";
import { OverviewWeather } from "../features/overview/OverviewWeather";

/**
 * Compose operational domains with independent queries, loading and failure boundaries.
 * @returns A responsive health overview linked to each domain's canonical details.
 */
export function Overview() {
    return (
        <>
            <PageHeader
                icon={LayoutDashboard}
                title="Overview"
                actions={
                    <>
                        <OverviewClock />
                        <OverviewWeather />
                    </>
                }
            />
            <OperationsOverview />
        </>
    );
}
