import { historyRanges } from "@homelab/contracts/infrastructure";
import { DetailSection, EmptyState, TimeRangeSelect } from "@homelab/ui";
import { ChartNoAxesCombined } from "lucide-react";
import type { ReactNode } from "react";

import type { useHistoryRange } from "./useInfrastructure";

/** Keep host and application history controls together and skip unconfigured queries.
 * @param props - Inspector anchor, shared history window and charts for the selected resource.
 * @returns One labelled section with a time picker or an unavailable state.
 */
export function ResourceHistorySection({
    anchor,
    history,
    children,
}: {
    readonly anchor: string;
    readonly history: ReturnType<typeof useHistoryRange>;
    readonly children: ReactNode;
}) {
    return (
        <DetailSection
            anchor={anchor}
            icon={ChartNoAxesCombined}
            title="Resource history"
            actions={
                history.configured && (
                    <TimeRangeSelect
                        ranges={historyRanges}
                        value={history.range}
                        onChange={history.onChange}
                    />
                )
            }
        >
            {history.configured ? (
                children
            ) : (
                <EmptyState message="Metrics history is not configured." />
            )}
        </DetailSection>
    );
}
