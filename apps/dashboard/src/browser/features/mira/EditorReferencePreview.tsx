import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import { useEffectEvent, useLayoutEffect, useState } from "react";

import type { EditorReference } from "./editorReferences";
import { ReferencePreviewCard } from "./ReferencePreviewCard";
import { measureReference, useReferencePosition } from "./useReferencePosition";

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
    useReferencePosition(root, floating, shown?.range ?? "link");
    const insidePreview = useEffectEvent(
        (event: Event) => floating !== null && event.composedPath().includes(floating)
    );
    const hitTest = useEffectEvent((e: PointerEvent) => {
        // Dragging the preview's scrollbar must not start the leave timer.
        if (insidePreview(e)) return shown;
        if (e.pointerType !== "mouse" || e.buttons || !(e.target instanceof Element))
            return null;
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
    const enabled = mentions.some((m) => m.kind !== "pr");
    useLayoutEffect(() => {
        if (!root || !enabled) return;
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
        function outside(event: Event) {
            if (!insidePreview(event)) close();
        }
        function key(e: KeyboardEvent) {
            if (!e.isComposing) close();
        }
        const doc = root.ownerDocument;
        doc.addEventListener("pointermove", move, { passive: true });
        doc.addEventListener("pointerdown", outside);
        doc.addEventListener("keydown", key);
        doc.addEventListener("scroll", outside, true);
        doc.documentElement.addEventListener("pointerleave", close);
        return () => {
            clearTimeout(timer);
            doc.removeEventListener("pointermove", move);
            doc.removeEventListener("pointerdown", outside);
            doc.removeEventListener("keydown", key);
            doc.removeEventListener("scroll", outside, true);
            doc.documentElement.removeEventListener("pointerleave", close);
        };
    }, [root, enabled]);
    return shown && shown.kind !== "pr" ? (
        <ReferencePreviewCard
            ref={setFloating}
            onDismiss={() => setActive(null)}
            kind={shown.kind}
            value={shown.value}
            role="tooltip"
            anchor={root}
        />
    ) : null;
}
