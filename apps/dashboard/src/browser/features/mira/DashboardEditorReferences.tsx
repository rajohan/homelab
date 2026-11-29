import { taskReferenceBatchSize } from "@homelab/contracts/mira";
import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useState } from "react";

import { api } from "../../api/client";
import { EditorReferencePreview } from "./EditorReferencePreview";
import { type EditorReference, editorReferences } from "./editorReferences";
import { ReferenceSuggestions } from "./ReferenceSuggestions";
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
    const tasks = useQuery({
        queryKey: ["operations", "mira", "task-references", settled],
        enabled: Boolean(settled),
        staleTime: 15_000,
        queryFn: async ({ signal }) => {
            const ids = settled.split(",").map(Number);
            const result: number[] = [];
            for (let i = 0; i < ids.length; i += taskReferenceBatchSize) {
                const batch = ids.slice(i, i + taskReferenceBatchSize);
                result.push(
                    ...(await api.mira.tasks.references.query(batch, { signal }))
                );
            }
            return result;
        },
    });
    const numbers = new Set(tasks.isError ? [] : tasks.data);
    const mentions = refs.filter(
        (r) => r.kind !== "task" || numbers.has(Number(r.value))
    );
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
