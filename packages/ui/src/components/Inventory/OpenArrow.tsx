import { ArrowRight } from "lucide-react";

import { cn } from "../../lib/classNames";

/** Mark a link or button that opens another view or the details of a record.
 * @param props - Optional alignment and color within the host control.
 * @returns A decorative arrow. The surrounding control supplies its name and focus.
 */
export function OpenArrow({ className }: { readonly className?: string }) {
    return (
        <ArrowRight
            data-ui="open-arrow"
            size={16}
            aria-hidden="true"
            className={cn("shrink-0", className)}
        />
    );
}
