import { Badge, BreakableName, OpenArrow, Timestamp } from "@homelab/ui";

import type { SecurityRow } from "./securityRows";

/** Open one detection, block, exemption, change or data source from any of the security lists.
 * @param props - The row, whether its detail is open, and the action that opens it.
 * @returns A full-width button with the client or rule, its time, its measure and its state.
 */
export function SecurityLine({
    row,
    selected,
    onOpen,
}: {
    readonly row: SecurityRow;
    readonly selected: boolean;
    readonly onOpen: () => void;
}) {
    return (
        <button
            type="button"
            className="incident-line"
            aria-pressed={selected}
            onClick={onOpen}
        >
            <row.icon size={18} aria-hidden="true" className={row.color} />
            <span className="incident-name">
                <span className="line-clamp-2 font-medium wrap-anywhere">
                    <BreakableName>{row.title}</BreakableName>
                </span>
                <span className="line-clamp-2 text-xs wrap-anywhere text-primary-400">
                    {row.subtitle}
                </span>
            </span>
            <span className="incident-when">
                <span>{row.whenLabel}</span>
                {row.when ? (
                    <Timestamp value={row.when} />
                ) : (
                    (row.whenText ?? "Not reported")
                )}
            </span>
            <span className="incident-elapsed">{row.measure}</span>
            <span className="incident-state">
                <Badge tone={row.tone}>{row.state}</Badge>
            </span>
            <OpenArrow />
        </button>
    );
}
