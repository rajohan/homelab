import { Trash2 } from "lucide-react";
import type { ReactNode } from "react";

import { IconButton } from "./IconButton";

/**
 * Separate the delete confirmation trigger from navigation and the primary action.
 * @param props - Available record actions and an optional destructive action.
 * @returns A responsive toolbar with compact navigation on small detail surfaces.
 */
export function RecordActions({
    deleteLabel,
    onDelete,
    deleteDisabled,
    children,
}: {
    readonly deleteLabel: string;
    readonly onDelete?: (() => void) | undefined;
    readonly deleteDisabled?: boolean;
    readonly children: ReactNode;
}) {
    if (!onDelete && !children) return null;
    return (
        <div className="@container/record">
            <div className="flex flex-wrap items-center justify-end gap-2 @max-[13rem]/record:gap-1 [&>:is(a,button)]:min-h-11 @max-[20rem]/record:[&>:is(a,button)]:px-2 @max-[13rem]/record:[&>:is(a,button)]:px-1.5 @max-[18rem]/record:[&>a]:min-w-11">
                {onDelete && (
                    <IconButton
                        variant="danger"
                        className="me-auto"
                        label={deleteLabel}
                        icon={Trash2}
                        onClick={onDelete}
                        disabled={deleteDisabled}
                    />
                )}
                {children}
            </div>
        </div>
    );
}
