import type { BackupState } from "@homelab/contracts/backups";
import { Badge } from "@homelab/ui";

const presentation = {
    healthy: { label: "Healthy", tone: "positive" },
    running: { label: "Running", tone: "info" },
    failed: { label: "Failed", tone: "danger" },
    overdue: { label: "Overdue", tone: "warning" },
    disabled: { label: "Disabled", tone: "warning" },
    unknown: { label: "Unknown", tone: "warning" },
} as const;

/**
 * Show a task's current state independently of its last successful backup.
 * @returns A compact badge with missing health never colored green.
 */
export function BackupStatus({ state }: { readonly state: BackupState }) {
    const display = presentation[state];
    return (
        <Badge tone={display.tone} className="shrink-0 whitespace-nowrap">
            {display.label}
        </Badge>
    );
}
