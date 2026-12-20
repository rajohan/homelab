import { BreakableName, OpenArrow } from "@homelab/ui";
import type { LucideIcon } from "lucide-react";
import { type ReactNode, useId } from "react";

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
    menu,
    onSelect,
}: {
    readonly id: string;
    readonly name: string;
    readonly icon: LucideIcon;
    readonly detail: ReactNode;
    readonly context?: string;
    readonly status: ReactNode;
    readonly children?: ReactNode;
    /** Use null for rows without actions in a directory that also contains menus. */
    readonly menu?: ReactNode;
    readonly onSelect: () => void;
}) {
    const description = useId();
    const inlineArrow = menu !== undefined;
    return (
        <div className="action-row resource-entry">
            <button
                type="button"
                id={id}
                className="resource-open"
                aria-label={`Inspect ${name}${context ? " on " + context : ""}`}
                aria-describedby={[
                    description + "-info",
                    description + "-status",
                    children && description + "-values",
                ]
                    .filter(Boolean)
                    .join(" ")}
                onClick={onSelect}
            >
                <Icon size={18} className="mt-0.5 text-accent-300" aria-hidden="true" />
                <span className="resource-identity min-w-0">
                    <span
                        className={
                            inlineArrow
                                ? "arrow-link block font-medium"
                                : "block font-medium"
                        }
                    >
                        <BreakableName>{name}</BreakableName>
                        {inlineArrow && <OpenArrow className="text-primary-400" />}
                    </span>
                    <span
                        id={description + "-info"}
                        className="resource-description mt-1 block min-w-0 text-xs leading-relaxed text-primary-400"
                    >
                        {detail}
                    </span>
                </span>
                <span className="resource-state" id={description + "-status"}>
                    {status}
                </span>
                {children && (
                    <span className="resource-values" id={description + "-values"}>
                        {children}
                    </span>
                )}
                {!inlineArrow && <OpenArrow className="text-primary-400" />}
            </button>
            {menu && <div className="row-control">{menu}</div>}
        </div>
    );
}
