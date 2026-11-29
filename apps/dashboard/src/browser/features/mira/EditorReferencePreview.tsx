import { useFloating } from "@floating-ui/react";
import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import { useEffectEvent, useLayoutEffect, useState } from "react";

import { type EditorReference, measureReference } from "./editorReferences";
import { referenceCardPosition } from "./referenceCardPosition";
import { ReferencePreviewCard } from "./ReferencePreviewCard";

/** Preview validated references under the mouse without moving the editing caret.
 * @returns The same hover card as the saved document, anchored to its text range.
 */
export function EditorReferencePreview({ mentions }: { mentions: EditorReference[] }) {
    const [editor] = useLexicalComposerContext();
    const [active, setActive] = useState<EditorReference | null>(null);
    const [floating, setFloating] = useState<HTMLDivElement | null>(null);
    const shown = active && mentions.includes(active) ? active : null;
    const [root, setRoot] = useState<HTMLElement | null>(null);
    useLayoutEffect(() => editor.registerRootListener(setRoot), [editor]);
    const { floatingStyles, refs } = useFloating({
        ...referenceCardPosition,
        open: Boolean(shown),
        elements: { reference: root, floating },
    });
    useLayoutEffect(() => {
        const range = shown && measureReference(shown.range);
        if (range && root) {
            refs.setPositionReference({
                getBoundingClientRect: () => range.getBoundingClientRect(),
                getClientRects: () => range.getClientRects(),
                contextElement: root,
            });
        } else refs.setPositionReference(null);
    }, [shown, root, refs]);
    const hitTest = useEffectEvent((e: PointerEvent) => {
        if (e.pointerType !== "mouse" || e.buttons || !(e.target instanceof Element))
            return null;
        if (floating?.contains(e.target)) return shown;
        const target = e.target;
        if (!root?.contains(target)) return null;
        return (
            mentions.find(
                (m) =>
                    m.kind !== "pr" &&
                    target.contains(m.range.startContainer) &&
                    [...(measureReference(m.range)?.getClientRects() ?? [])].some(
                        (r) =>
                            e.clientX >= r.left &&
                            e.clientX < r.right &&
                            e.clientY >= r.top &&
                            e.clientY < r.bottom
                    )
            ) ?? null
        );
    });
    useLayoutEffect(() => {
        if (!root) return;
        let over: EditorReference | null = null;
        let timer: ReturnType<typeof setTimeout> | undefined;
        function move(e: PointerEvent) {
            const next = hitTest(e);
            if (next === over) return;
            over = next;
            clearTimeout(timer);
            timer = setTimeout(() => setActive(next), next ? 200 : 100);
        }
        function close() {
            clearTimeout(timer);
            over = null;
            setActive(null);
        }
        function key(e: KeyboardEvent) {
            if (e.key === "Escape") close();
        }
        const doc = root.ownerDocument;
        doc.addEventListener("pointermove", move, { passive: true });
        doc.addEventListener("pointerdown", close);
        doc.addEventListener("keydown", key);
        doc.addEventListener("scroll", close, true);
        doc.documentElement.addEventListener("pointerleave", close);
        return () => {
            clearTimeout(timer);
            doc.removeEventListener("pointermove", move);
            doc.removeEventListener("pointerdown", close);
            doc.removeEventListener("keydown", key);
            doc.removeEventListener("scroll", close, true);
            doc.documentElement.removeEventListener("pointerleave", close);
        };
    }, [root]);
    return shown && shown.kind !== "pr" ? (
        <ReferencePreviewCard
            ref={setFloating}
            kind={shown.kind}
            value={shown.value}
            role="tooltip"
            anchor={root}
            style={floatingStyles}
        />
    ) : null;
}
