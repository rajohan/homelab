import { Button, Inspector } from "@homelab/ui";
import { ChartSpline } from "lucide-react";

import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { CapacityForecast } from "./CapacityForecast";

/** Open the same capacity inspector from the two related inventories.
 * @param props - Limit the backup entry point to PBS storage and logical backups.
 * @returns A labelled trigger and, on demand, the measurements for the selected group.
 */
export function CapacityButton({ backups = false }: { readonly backups?: boolean }) {
    const [open, select] = useInspectorSelection<true>();
    return (
        <>
            <Button
                aria-label="View capacity forecast"
                aria-expanded={!!open}
                icon={ChartSpline}
                variant="secondary"
                size="sm"
                className="@max-[58rem]/inventory-tools:size-11 @max-[58rem]/inventory-tools:px-0"
                onClick={() => select(open ? undefined : true)}
            >
                <span className="@max-[58rem]/inventory-tools:sr-only">Forecast</span>
            </Button>
            {open && (
                <Inspector
                    title="Capacity forecast"
                    compactTitle="Forecast"
                    icon={ChartSpline}
                    returnTo={backups ? "backups" : "storage"}
                    onClose={() => select(undefined)}
                >
                    <CapacityForecast backups={backups} />
                </Inspector>
            )}
        </>
    );
}
