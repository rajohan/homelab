import { type ComponentProps, useEffectEvent, useLayoutEffect } from "react";
import { createPortal } from "react-dom";

import { DayReferencePreview } from "../calendar/DayReferencePreview";
import { TaskReferencePreview } from "./TaskReferencePreview";

const previews = new WeakMap<Document, () => void>();

/** Show the same task or day preview for a saved link and editable text.
 * @returns The positioned preview inside its owning dialog or page.
 */
export function ReferencePreviewCard({
    kind,
    value,
    anchor,
    onDismiss,
    ...props
}: ComponentProps<"div"> & {
    kind: "day" | "task";
    value: string;
    anchor: HTMLElement | null;
    onDismiss: () => void;
}) {
    const dismiss = useEffectEvent(onDismiss);
    useLayoutEffect(() => {
        // Hovering another date must not leave a second card over a focused link.
        const doc = anchor?.ownerDocument ?? document;
        const close = () => dismiss();
        previews.get(doc)?.();
        previews.set(doc, close);
        function escape(event: KeyboardEvent) {
            if (event.key !== "Escape" || event.isComposing) return;
            event.preventDefault();
            close();
        }
        doc.addEventListener("keydown", escape, true);
        return () => {
            if (previews.get(doc) === close) previews.delete(doc);
            doc.removeEventListener("keydown", escape, true);
        };
    }, [anchor]);
    return createPortal(
        <div
            {...props}
            className="not-prose invisible fixed z-85 max-h-(--suggestion-room) w-max max-w-[min(19rem,calc(var(--popup-width)-0.5rem))] space-y-1 overflow-y-auto overscroll-contain rounded-lg border border-primary-600 bg-surface-card px-3 py-2 text-sm text-primary-100 shadow-lg"
        >
            {kind === "task" ? (
                <TaskReferencePreview number={Number(value)} />
            ) : (
                <DayReferencePreview date={value} />
            )}
        </div>,
        anchor?.closest<HTMLElement>('[data-ui="dialog-panel"],dialog') ?? document.body
    );
}
