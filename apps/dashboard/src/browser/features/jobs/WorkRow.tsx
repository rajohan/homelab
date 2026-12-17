import { BreakableName, OpenArrow, Timestamp } from "@homelab/ui";
import type { ReactNode } from "react";

/** Put the latest work message and its timing beside one opener, independent of secondary actions.
 * @param props - Identity and status, when this item was recorded and the action to inspect it.
 * @returns A keyboard-accessible row shared by scheduled, queued, agent and code work.
 */
export function WorkRow({
    id,
    title,
    icon,
    status,
    onSelect,
    selected,
    accessory,
    reserveStop = false,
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
    readonly accessory?: ReactNode;
    readonly reserveStop?: boolean;
    readonly time: string | null;
    readonly timeLabel: string;
    readonly description?: ReactNode;
    readonly children?: ReactNode;
}) {
    return (
        <div
            className="action-row job-row @container"
            data-selected={selected || undefined}
        >
            <button
                type="button"
                className="job-open"
                id={id}
                onClick={onSelect}
                aria-current={selected ? "true" : undefined}
            >
                <span aria-hidden="true" className="job-icon">
                    {icon}
                </span>
                <span className="job-name">
                    <span className="sr-only">Open details for </span>
                    <BreakableName>{title}</BreakableName>
                </span>
                {description && (
                    <span className="job-message line-clamp-2">{description}</span>
                )}
                {children && <span className="job-facts">{children}</span>}
                <span className="job-time">
                    <span>{timeLabel}</span>
                    {time && <Timestamp value={time} />}
                </span>
                <span className="job-state">{status}</span>
                <OpenArrow className="text-primary-400" />
            </button>
            {(accessory || reserveStop) && (
                <div data-stop-slot={reserveStop || undefined} className="job-action">
                    {accessory}
                </div>
            )}
        </div>
    );
}
