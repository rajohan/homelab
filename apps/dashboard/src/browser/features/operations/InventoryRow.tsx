import { BreakableName, OpenArrow, Timestamp } from "@homelab/ui";
import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";

/** Keep menus on the outer edge and a separate slot for direct actions such as Stop.
 * @param props - Identity and status, when this item was recorded and the action to inspect it.
 * @returns A keyboard-accessible row shared by inventories, runs and schedules.
 */
export function InventoryRow({
    id,
    title,
    icon,
    status,
    onSelect,
    selected,
    expanded,
    accessory,
    reserveAction,
    time,
    timeLabel,
    description,
    children,
}: {
    readonly id: string;
    readonly title: string;
    readonly icon: ReactNode;
    readonly status: ReactNode;
    readonly onSelect: () => void;
    readonly selected?: boolean;
    readonly expanded?: boolean | undefined;
    readonly accessory?: ReactNode;
    readonly reserveAction?: "button" | "icon" | undefined;
    readonly time: string | null;
    readonly timeLabel: ReactNode;
    readonly description?: ReactNode;
    readonly children?: ReactNode;
}) {
    const inlineArrow = Boolean(accessory || reserveAction);
    const arrow =
        expanded === undefined ? (
            <OpenArrow className="text-primary-400" />
        ) : (
            <ChevronDown
                aria-hidden
                size={16}
                className={`inventory-fold text-primary-300 motion-safe:transition-transform ${expanded ? "rotate-180" : ""}`}
            />
        );
    return (
        <div
            className="action-row inventory-row @container"
            data-selected={selected || undefined}
        >
            <button
                type="button"
                className="inventory-open"
                id={id}
                onClick={onSelect}
                aria-expanded={expanded}
                aria-current={selected ? "true" : undefined}
            >
                <span aria-hidden="true" className="inventory-icon">
                    {icon}
                </span>
                <span
                    className={
                        inlineArrow ? "inventory-name arrow-link" : "inventory-name"
                    }
                >
                    {expanded === undefined && (
                        <span className="sr-only">Open details for </span>
                    )}
                    <span className="inventory-label">
                        <BreakableName>{title}</BreakableName>
                    </span>
                    {inlineArrow && arrow}
                </span>
                {description && (
                    <span className="inventory-message line-clamp-2">{description}</span>
                )}
                {children && <span className="inventory-facts">{children}</span>}
                {timeLabel && (
                    <span className="inventory-time">
                        <span>{timeLabel}</span>
                        {time && <Timestamp value={time} />}
                    </span>
                )}
                <span className="inventory-state">{status}</span>
                {!inlineArrow && arrow}
            </button>
            {(accessory || reserveAction) && (
                <div
                    data-action-slot={reserveAction}
                    className="row-control inventory-action"
                >
                    {accessory}
                </div>
            )}
        </div>
    );
}
