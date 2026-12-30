import { Badge, BreakableName, OpenArrow, Timestamp } from "@homelab/ui";

import { ClientText } from "./ClientText";
import type { SecurityRow } from "./securityRows";

/** Open one detection, block, exemption, change or data source from any of the security lists.
 * @param props - The row, its focus target, whether its detail is open, and the action that opens it.
 * @returns A full-width button with the client or rule, its time, its measure and its state.
 */
export function SecurityLine({
    triggerId,
    row,
    selected,
    onOpen,
}: {
    readonly triggerId: string;
    readonly row: SecurityRow;
    readonly selected: boolean;
    readonly onOpen: () => void;
}) {
    return (
        <button
            type="button"
            id={triggerId}
            className="incident-line security-line"
            aria-pressed={selected}
            onClick={onOpen}
        >
            <row.icon size={18} aria-hidden="true" className={row.color} />
            <span className="incident-name">
                <span className="line-clamp-2 font-medium wrap-anywhere">
                    <BreakableName>{row.title}</BreakableName>
                </span>
            </span>
            <Badge className="incident-state" tone={row.tone}>
                {row.state}
            </Badge>
            <span className="security-note line-clamp-2 text-xs wrap-anywhere text-primary-400">
                {row.request ? <ClientText text={row.subtitle} /> : row.subtitle}
            </span>
            <span className="security-metrics contents">
                <span className="incident-when">
                    {row.when && (
                        <span
                            className={
                                row.whenLabel === "Expires"
                                    ? undefined
                                    : "security-time-label"
                            }
                        >
                            {row.whenLabel}
                        </span>
                    )}
                    {row.when ? (
                        <Timestamp value={row.when} />
                    ) : (
                        (row.whenText ?? "Not reported")
                    )}
                </span>
                {row.measure && <span className="incident-elapsed">{row.measure}</span>}
            </span>
            <OpenArrow />
        </button>
    );
}
