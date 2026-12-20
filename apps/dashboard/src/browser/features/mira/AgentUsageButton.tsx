import { Button } from "@homelab/ui";
import { ChartNoAxesCombined } from "lucide-react";

import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { AgentUsage } from "./AgentUsage";

/** Open the same account-wide statistics from model settings or run history.
 * @param props - The list to return to when the inspector closes.
 * @returns A compact trigger that preserves the originating selection and filters.
 */
export function AgentUsageButton({ from }: { readonly from: "agents" | "runs" }) {
    const [open, select] = useInspectorSelection<true>();
    return (
        <>
            <Button
                aria-label="View agent usage"
                aria-expanded={!!open}
                icon={ChartNoAxesCombined}
                variant="secondary"
                size="sm"
                className="@max-[58rem]/inventory-tools:size-11 @max-[58rem]/inventory-tools:px-0 @max-[28rem]/defaults:size-11 @max-[28rem]/defaults:px-0"
                onClick={() => select(open ? undefined : true)}
            >
                <span className="@max-[58rem]/inventory-tools:sr-only @max-[28rem]/defaults:sr-only">
                    Usage
                </span>
            </Button>
            {open && <AgentUsage returnTo={from} onClose={() => select(undefined)} />}
        </>
    );
}
