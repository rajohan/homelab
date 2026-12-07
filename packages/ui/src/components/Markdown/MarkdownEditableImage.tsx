import type { ImageSize } from "@homelab/markdown/imageLayout";
import { AlignLeft, RectangleHorizontal, RotateCcw, WrapText } from "lucide-react";
import { type PointerEvent, useContext, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { Button } from "../Button/Button";
import { DropdownMenu } from "../DropdownMenu/DropdownMenu";
import { MarkdownExternalImagesContext } from "./MarkdownContexts";
import { MarkdownImage } from "./MarkdownImage";
import { markdownImageHost } from "./markdownImageHost";
import { markdownImageUrl } from "./markdownImageUrl";
import { useShownExternalImage } from "./useShownExternalImage";

const placements = [
    { id: "auto", label: "Automatic placement", icon: WrapText },
    { id: "inline", label: "Inline with text", icon: AlignLeft },
    { id: "block", label: "On its own line", icon: RectangleHorizontal },
] as const;
// Corners come last, so that they lie over the ends of the edges.
const zones = {
    n: "top",
    s: "bottom",
    w: "left",
    e: "right",
    nw: "top left",
    ne: "top right",
    sw: "bottom left",
    se: "bottom right",
} as const;

function constrain(width: number, max: number) {
    return Math.max(Math.min(24, max), Math.min(Math.round(width), Math.floor(max)));
}
function anchored() {
    return typeof CSS !== "undefined" && CSS.supports("anchor-name: --image");
}
/** Resize a Markdown image proportionally using pointer capture or the keyboard.
 * Its edges and corners are invisible zones that resize it like a window.
 * The controls of an image inside a link are drawn in the field's layer outside the editable
 * text and laid over the image, because a link must not contain buttons: they would be
 * announced as part of the link, and pressing one could follow it.
 * @returns Editable image, resize zones and placement actions.
 */
export function MarkdownEditableImage({
    onChange,
    image,
    linked = false,
}: {
    onChange: (size: ImageSize) => void;
    image: ImageSize & { url: string; alt: string; title: string };
    linked?: boolean;
}) {
    const external = useContext(MarkdownExternalImagesContext);
    const frame = useRef<HTMLSpanElement>(null);
    const [layer, setLayer] = useState<Element | null>(null);
    // Kept stable by the React Compiler, so the layer is looked up once per mount.
    function attach(element: HTMLSpanElement | null) {
        frame.current = element;
        setLayer(
            element
                ?.closest(".markdown-field-frame")
                ?.querySelector("[data-markdown-image-layer]") ?? null
        );
    }
    const anchor = `--markdown-image-${useId().replaceAll(/[^\dA-Za-z]/g, "")}`;
    const [shown, show] = useShownExternalImage(image.url);
    const [unavailable, setUnavailable] = useState("");
    const [pointed, setPointed] = useState(false);
    const [engaged, setEngaged] = useState(false);
    const [focused, setFocused] = useState(false);
    const outside = linked && layer !== null && anchored();
    const host = external === "ask" ? markdownImageHost(image.url) : undefined;
    // A source that cannot be displayed is shown as unavailable, never as withheld.
    const displayable = markdownImageUrl(image.url);
    const withheld = displayable && Boolean(host) && !shown;
    const drawn = displayable && unavailable !== image.url && !withheld;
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
    function begin(event: PointerEvent<HTMLButtonElement>, zone: string) {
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
            dx: Number(zone.endsWith("e")) - Number(zone.endsWith("w")),
            dy: Number(zone.startsWith("s")) - Number(zone.startsWith("n")),
        };
    }
    function widthAt(event: PointerEvent<HTMLButtonElement>) {
        const start = drag.current;
        if (!start || start.id !== event.pointerId) return null;
        const ratio = start.height / start.width;
        const delta =
            ((event.clientX - start.x) * start.dx +
                (event.clientY - start.y) * start.dy * ratio) /
            (start.dx * start.dx + start.dy * start.dy * ratio * ratio);
        return constrain(start.width + delta, start.max);
    }
    function cancel() {
        drag.current = null;
        setPreview(null);
    }
    const active = pointed || engaged || focused || preview !== null;
    const controls = (
        <>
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
            {Object.entries(zones).map(([zone, side]) => (
                <button
                    key={zone}
                    type="button"
                    className="markdown-image-handle"
                    data-zone={zone}
                    data-corner={zone.length === 2 || undefined}
                    aria-label={`Resize image from ${side}`}
                    title="Drag to resize · Arrow keys to adjust"
                    tabIndex={zone === "se" ? 0 : -1}
                    onPointerDown={(e) => begin(e, zone)}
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
        </>
    );
    return (
        <span
            ref={attach}
            className="markdown-editable-image"
            style={outside ? { anchorName: anchor } : undefined}
            data-image-layout={image.layout}
            data-resizing={preview !== null || undefined}
            data-active={(outside && active) || undefined}
            contentEditable={false}
            onPointerEnter={outside ? () => setPointed(true) : undefined}
            onPointerLeave={outside ? () => setPointed(false) : undefined}
        >
            <MarkdownImage
                src={image.url}
                alt={image.alt}
                title={image.title || undefined}
                width={preview ?? image.width}
                external={external}
                // The frame places the image; a withheld one only has to know to be compact.
                layout={withheld && image.layout === "inline" ? "inline" : "auto"}
                actionAnchor={outside ? `${anchor}-show` : undefined}
                onUnavailable={() => setUnavailable(image.url)}
            />
            {outside
                ? createPortal(
                      <>
                          {withheld && (
                              <Button
                                  variant="secondary"
                                  size="sm"
                                  className="markdown-image-show"
                                  style={{ positionAnchor: `${anchor}-show` }}
                                  aria-label={`Show image from ${host}`}
                                  onClick={show}
                              >
                                  Show image
                              </Button>
                          )}
                          <span
                              className="markdown-image-overlay"
                              style={{ positionAnchor: anchor }}
                              data-active={active || undefined}
                              data-has-image={drawn || undefined}
                              data-withheld={withheld || undefined}
                              onPointerEnter={() => setEngaged(true)}
                              onPointerLeave={() => setEngaged(false)}
                              onFocus={() => setFocused(true)}
                              onBlur={(event) =>
                                  setFocused(
                                      event.currentTarget.contains(event.relatedTarget)
                                  )
                              }
                          >
                              {controls}
                          </span>
                      </>,
                      layer
                  )
                : controls}
        </span>
    );
}
