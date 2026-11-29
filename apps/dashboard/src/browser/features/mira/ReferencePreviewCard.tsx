import { FloatingPortal } from "@floating-ui/react";
import type { ComponentProps } from "react";

import { DayReferencePreview } from "../calendar/DayReferencePreview";
import { TaskReferencePreview } from "./TaskReferencePreview";

/** Show the same task or day preview for a saved link and editable text.
 * @returns The positioned preview inside its owning dialog or page.
 */
export function ReferencePreviewCard({
    kind,
    value,
    anchor,
    ...props
}: ComponentProps<"div"> & {
    kind: "day" | "task";
    value: string;
    anchor: HTMLElement | null;
}) {
    return (
        <FloatingPortal
            root={
                anchor?.closest<HTMLElement>('[data-ui="dialog-panel"],dialog') ??
                document.body
            }
        >
            <div
                {...props}
                className="not-prose z-85 w-max max-w-[min(19rem,calc(100vw-1.5rem))] space-y-1 rounded-lg border border-primary-600 bg-surface-card px-3 py-2 text-sm text-primary-100 shadow-lg"
            >
                {kind === "task" ? (
                    <TaskReferencePreview number={Number(value)} />
                ) : (
                    <DayReferencePreview date={value} />
                )}
            </div>
        </FloatingPortal>
    );
}
