import { Badge, Button } from "@homelab/ui";
import type { LucideIcon } from "lucide-react";

/** Show one local setup result or the action that still needs confirmation.
 * @param props - Local availability, optional problem and device-specific action.
 * @returns A Windows device row with a stable status column.
 */
export function WindowsSetupRow({
    icon: Icon,
    title,
    problem,
    status,
    tone,
    action,
}: {
    icon: LucideIcon;
    title: string;
    problem?: string | null | undefined;
    status: string;
    tone?: "neutral" | "positive" | "warning";
    action?:
        | { icon: LucideIcon; label: string; disabled: boolean; run: () => void }
        | undefined;
}) {
    return (
        <div className="grid min-h-14 grid-cols-[auto_1fr_auto] items-center gap-x-3 gap-y-1 py-2.5 text-sm last:min-h-11 last:pb-0">
            <Icon size={18} aria-hidden="true" className="text-primary-400" />
            <span className="font-medium">{title}</span>
            {action && !problem ? (
                <Button
                    variant="secondary"
                    size="sm"
                    className="w-32 @max-[18rem]/pc-setup:col-span-full @max-[18rem]/pc-setup:w-full"
                    disabled={action.disabled}
                    icon={action.icon}
                    onClick={action.run}
                >
                    {action.label}
                </Button>
            ) : (
                <Badge tone={problem ? "warning" : (tone ?? "neutral")}>
                    {problem ? "Unavailable" : status}
                </Badge>
            )}
            {problem && (
                <p className="col-span-2 col-start-2 text-primary-300">{problem}</p>
            )}
        </div>
    );
}
