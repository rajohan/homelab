import type { ImageSize } from "@homelab/markdown/imageLayout";
import { AlignLeft, RectangleHorizontal, RotateCcw, WrapText } from "lucide-react";
import { type PointerEvent, useContext, useRef, useState } from "react";

import { DropdownMenu } from "../DropdownMenu/DropdownMenu";
import { MarkdownExternalImagesContext } from "./MarkdownContexts";
import { MarkdownImage } from "./MarkdownImage";

const placements = [
    { id: "auto", label: "Automatic placement", icon: WrapText },
    { id: "inline", label: "Inline with text", icon: AlignLeft },
    { id: "block", label: "On its own line", icon: RectangleHorizontal },
] as const;
const corners = ["nw", "ne", "sw", "se"] as const;

function constrain(width: number, max: number) {
    return Math.max(Math.min(24, max), Math.min(Math.round(width), Math.floor(max)));
}
/** Resize a Markdown image proportionally using pointer capture or the keyboard.
 * @returns Editable image, corner handles and placement actions.
 */
export function MarkdownEditableImage({
    onChange,
    image,
}: {
    onChange: (size: ImageSize) => void;
    image: ImageSize & { url: string; alt: string; title: string };
}) {
    const external = useContext(MarkdownExternalImagesContext);
    const frame = useRef<HTMLSpanElement>(null);
    const drag = useRef<{
        id: number;
        x: number;
        y: number;
        width: number;
        height: number;
        max: number;
        dx: number;
        dy: number;
    } | null>(null);
    const [preview, setPreview] = useState<number | null>(null);
    function bounds() {
        const editor = frame.current?.closest<HTMLElement>('[contenteditable="true"]');
        if (!editor) return 4096;
        const css = getComputedStyle(editor);
        return Math.max(
            1,
            Math.min(
                4096,
                editor.clientWidth -
                    Number(css.paddingLeft.replace("px", "")) -
                    Number(css.paddingRight.replace("px", ""))
            )
        );
    }
    function begin(event: PointerEvent<HTMLButtonElement>, corner: string) {
        if (!event.isPrimary || event.button !== 0 || drag.current) return;
        const rect = frame.current?.querySelector("img")?.getBoundingClientRect();
        if (!rect?.width || !rect.height) return;
        event.preventDefault();
        event.stopPropagation();
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = {
            id: event.pointerId,
            x: event.clientX,
            y: event.clientY,
            width: rect.width,
            height: rect.height,
            max: bounds(),
            dx: corner.endsWith("e") ? 1 : -1,
            dy: corner.startsWith("s") ? 1 : -1,
        };
    }
    function widthAt(event: PointerEvent<HTMLButtonElement>) {
        const start = drag.current;
        if (!start || start.id !== event.pointerId) return null;
        const ratio = start.height / start.width;
        const delta =
            ((event.clientX - start.x) * start.dx +
                (event.clientY - start.y) * start.dy * ratio) /
            (1 + ratio * ratio);
        return constrain(start.width + delta, start.max);
    }
    function cancel() {
        drag.current = null;
        setPreview(null);
    }
    return (
        <span
            ref={frame}
            className="markdown-editable-image"
            data-image-layout={image.layout}
            data-resizing={preview !== null || undefined}
            contentEditable={false}
        >
            <MarkdownImage
                src={image.url}
                alt={image.alt}
                title={image.title || undefined}
                width={preview ?? image.width}
                external={external}
            />
            <span className="markdown-image-settings">
                <DropdownMenu
                    label="Image options"
                    actions={[
                        ...placements.map((p) => ({
                            ...p,
                            disabled: p.id === image.layout,
                            onSelect: () =>
                                onChange({ layout: p.id, width: image.width }),
                        })),
                        {
                            id: "reset-width",
                            label: "Reset image size",
                            icon: RotateCcw,
                            disabled: image.width === null,
                            onSelect: () =>
                                onChange({ layout: image.layout, width: null }),
                        },
                    ]}
                />
            </span>
            {corners.map((corner, index) => (
                <button
                    key={corner}
                    type="button"
                    className="markdown-image-handle"
                    data-corner={corner}
                    aria-label={
                        "Resize image from " +
                        ["top left", "top right", "bottom left", "bottom right"][index]
                    }
                    title="Drag to resize · Arrow keys to adjust"
                    tabIndex={index === 3 ? 0 : -1}
                    onPointerDown={(e) => begin(e, corner)}
                    onPointerMove={(e) => {
                        const w = widthAt(e);
                        if (w !== null) setPreview(w);
                    }}
                    onPointerUp={(e) => {
                        const w = widthAt(e);
                        if (
                            w !== null &&
                            drag.current &&
                            (e.clientX !== drag.current.x || e.clientY !== drag.current.y)
                        )
                            onChange({ layout: image.layout, width: w });
                        cancel();
                    }}
                    onLostPointerCapture={cancel}
                    onPointerCancel={cancel}
                    onKeyDown={(e) => {
                        if (
                            !["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(
                                e.key
                            )
                        )
                            return;
                        e.preventDefault();
                        e.stopPropagation();
                        const w = frame.current
                            ?.querySelector("img")
                            ?.getBoundingClientRect().width;
                        if (w)
                            onChange({
                                layout: image.layout,
                                width: constrain(
                                    w +
                                        (e.key === "ArrowRight" || e.key === "ArrowUp"
                                            ? 1
                                            : -1) *
                                            (e.shiftKey ? 32 : 8),
                                    bounds()
                                ),
                            });
                    }}
                />
            ))}
        </span>
    );
}
