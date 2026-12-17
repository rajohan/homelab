import { RefreshCw, ShieldCheck } from "lucide-react";

import { Badge, Button, SectionPanel, SuccessNotice } from "../../../../index";
import type { AccountPanelProps } from "../../types";

/**
 * Present offline recovery separately from the enrolled authenticators.
 * @returns The remaining code count and guarded replacement action.
 */
export function RecoveryCodesPanel({ data, onAction, notice }: AccountPanelProps) {
    return (
        <SectionPanel
            compactActions={false}
            id="account-recovery"
            title="Recovery codes"
            description="Save these one-time codes offline. A new set replaces all previous codes and is shown only once."
            icon={ShieldCheck}
            badge={
                <Badge tone={data.recoveryCodesRemaining > 0 ? "positive" : "warning"}>
                    {data.recoveryCodesRemaining} unused
                </Badge>
            }
            actions={
                <Button
                    size="sm"
                    variant="secondary"
                    disabled={data.factors.length === 0}
                    onClick={() => onAction("recovery")}
                >
                    <RefreshCw aria-hidden="true" className="size-4" />
                    Create new codes
                </Button>
            }
        >
            {data.factors.length === 0 ? (
                <p className="text-sm text-amber-300">
                    Add a security method to create recovery codes.
                </p>
            ) : (
                notice && <SuccessNotice>{notice}</SuccessNotice>
            )}
        </SectionPanel>
    );
}
