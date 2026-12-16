import { BreakableName, OpenArrow } from "@homelab/ui";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

/**
 * Align an inventory item's identity, status and measurements independently of its menu.
 * @param props - The selectable resource, its readings and an optional separate control slot.
 * @returns One keyboard target for inspection, with sibling actions outside the button.
 */
export function ResourceEntry({
    id,
    name,
    icon: Icon,
    detail,
    context,
    status,
    children,
    controls,
    onSelect,
}: {
    readonly id: string;
    readonly name: string;
    readonly icon: LucideIcon;
    readonly detail: ReactNode;
    readonly context?: string;
    readonly status: ReactNode;
    readonly children?: ReactNode;
    readonly controls?: ReactNode;
    readonly onSelect: () => void;
}) {
    return (
        <div className="action-row resource-entry">
            <button
                type="button"
                id={id}
                className="resource-open"
                aria-label={`Inspect ${name}${context ? " on " + context : ""}`}
                aria-describedby={[
                    id + "-info",
                    id + "-status",
                    children && id + "-values",
                ]
                    .filter(Boolean)
                    .join(" ")}
                onClick={onSelect}
            >
                <Icon size={18} className="mt-0.5 text-accent-300" aria-hidden="true" />
                <span className="min-w-0">
                    <span className="block font-medium">
                        <BreakableName>{name}</BreakableName>
                    </span>
                    <span
                        id={id + "-info"}
                        className="mt-1 block min-w-0 text-xs leading-relaxed text-primary-400"
                    >
                        {detail}
                    </span>
                </span>
                <span className="resource-state" id={id + "-status"}>
                    {status}
                </span>
                {children && (
                    <span className="resource-values" id={id + "-values"}>
                        {children}
                    </span>
                )}
                <OpenArrow className="text-primary-400" />
            </button>
            {controls !== undefined && <div className="resource-control">{controls}</div>}
        </div>
    );
}
