import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import { useQueries } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useState } from "react";

import { EditorReferencePreview } from "./EditorReferencePreview";
import { type EditorReference, editorReferences } from "./editorReferences";
import { ReferenceSuggestions } from "./ReferenceSuggestions";
import { taskByNumber } from "./taskByNumber";
import { useReferenceQuery } from "./useReferenceQuery";

/** Decorate confirmed dashboard references and offer completions in editable Markdown.
 * @returns The editor's task and calendar suggestion menu.
 */
export function DashboardEditorReferences() {
    const [editor] = useLexicalComposerContext();
    const [refs, setRefs] = useState<EditorReference[]>([]);
    useLayoutEffect(() => {
        const update = () => {
            const found = editor.read(() => editorReferences(editor));
            setRefs((prev) => (prev.length === 0 && found.length === 0 ? prev : found));
        };
        update();
        return editor.registerUpdateListener(({ dirtyElements, dirtyLeaves }) => {
            if (dirtyElements.size > 0 || dirtyLeaves.size > 0) update();
        });
    }, [editor]);
    const key = [...new Set(refs.filter((r) => r.kind === "task").map((r) => r.value))]
        .toSorted()
        .join(",");
    const settled = useReferenceQuery(key);
    const tasks = useQueries({
        queries: settled ? settled.split(",").map((n) => taskByNumber(Number(n))) : [],
    });
    const valid = tasks
        .flatMap((q) => (q.data && !q.isError ? [q.data.number] : []))
        .join(",");
    const numbers = new Set(valid.split(","));
    const mentions = refs.filter((r) => r.kind !== "task" || numbers.has(r.value));
    useEffect(() => {
        if (typeof Highlight === "undefined" || !globalThis.CSS?.highlights) return;
        const name = "dashboard-reference";
        const layer = CSS.highlights.get(name) ?? new Highlight();
        const ranges = mentions.map((r) => r.range);
        for (const range of ranges) layer.add(range);
        if (ranges.length > 0) CSS.highlights.set(name, layer);
        return () => {
            for (const range of ranges) layer.delete(range);
            if (layer.size === 0 && CSS.highlights.get(name) === layer)
                CSS.highlights.delete(name);
        };
    }, [mentions]);
    return (
        <>
            <EditorReferencePreview mentions={mentions} />
            <ReferenceSuggestions />
        </>
    );
}
