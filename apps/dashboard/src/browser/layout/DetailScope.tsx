import { useLocation } from "@tanstack/react-router";
import type { PropsWithChildren } from "react";

import { type Detail, OpenDetail } from "./detailLink";
import { DetailPanel } from "./DetailPanel";
import { useInspectorSelection } from "./useInspectorSelection";

/** Keep one child per page or inspector. A child owns its own next step and never replaces its parent.
 * @param props - The page or record to keep mounted, including its scroll position and drafts.
 * @returns The original view and, when requested, its related record.
 */
export function DetailScope({ children }: PropsWithChildren) {
    const location = useLocation({ select: (location) => location.href });
    const [selection, select] = useInspectorSelection<{
        detail: Detail;
        location: string;
    }>();
    const detail = selection?.location === location ? selection.detail : undefined;
    if (selection && !detail) select(undefined);

    return (
        <OpenDetail value={(target) => select({ detail: target, location })}>
            {children}
            {detail && (
                <DetailPanel
                    key={JSON.stringify(detail)}
                    initial={detail}
                    onClose={() => select(undefined)}
                />
            )}
        </OpenDetail>
    );
}
