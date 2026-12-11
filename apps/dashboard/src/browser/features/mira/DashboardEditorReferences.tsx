import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import { useContext, useEffect, useLayoutEffect, useState } from "react";

import { addressedNames, ChatAgentsContext, ChatDraftContext } from "./chatAgents";
import { EditorReferencePreview } from "./EditorReferencePreview";
import {
    editorAgentMentions,
    type EditorReference,
    editorReferences,
} from "./editorReferences";
import { ReferenceSuggestions } from "./ReferenceSuggestions";
import { useReferenceQuery } from "./useReferenceQuery";
import { useTaskReferences } from "./useTaskReferences";

/** Show the ranges in a named CSS highlight while they are current.
 * @param name - The highlight's name in CSS.
 * @param ranges - The ranges to show.
 */
function useHighlight(name: string, ranges: readonly AbstractRange[]) {
    useEffect(() => {
        if (typeof Highlight === "undefined" || !globalThis.CSS?.highlights) return;
        const layer = CSS.highlights.get(name) ?? new Highlight();
        for (const range of ranges) layer.add(range);
        if (ranges.length > 0) CSS.highlights.set(name, layer);
        return () => {
            for (const range of ranges) layer.delete(range);
            if (layer.size === 0 && CSS.highlights.get(name) === layer)
                CSS.highlights.delete(name);
        };
    }, [name, ranges]);
}

/** Decorate confirmed dashboard references and offer completions in editable Markdown.
 * In Mira's chat it also marks the agents a message addresses.
 * @returns The editor's task, calendar and agent suggestion menu.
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
    const numbers = useTaskReferences(settled);
    const mentions = refs.filter(
        (r) => r.kind !== "task" || numbers.has(Number(r.value))
    );
    const ranges = mentions.map((r) => r.range);
    useHighlight("dashboard-reference", ranges);
    const addressees = useContext(ChatAgentsContext);
    // Only names the Markdown it sends addresses: formatting or code beside a name can
    // keep the server from reading it.
    const sent = addressedNames(useContext(ChatDraftContext));
    // Names are single words, so one string carries them and changes only with them.
    const known =
        addressees &&
        [
            "all",
            ...(addressees.mira ? ["mira"] : []),
            ...addressees.agents.map((agent) => agent.name.toLowerCase()),
        ]
            .filter((name) => sent.has(name))
            .join(" ");
    const [addressed, setAddressed] = useState<StaticRange[]>([]);
    useLayoutEffect(() => {
        if (known === null) return;
        const names = new Set(known.split(" "));
        const update = () => {
            const found = editor.read(() => editorAgentMentions(editor, names));
            setAddressed((prev) =>
                prev.length === 0 && found.length === 0 ? prev : found
            );
        };
        update();
        return editor.registerUpdateListener(({ dirtyElements, dirtyLeaves }) => {
            if (dirtyElements.size > 0 || dirtyLeaves.size > 0) update();
        });
    }, [editor, known]);
    useHighlight("dashboard-agent", addressed);
    return (
        <>
            <EditorReferencePreview mentions={mentions} />
            <ReferenceSuggestions />
        </>
    );
}
