import { $isCodeNode, CodeNode } from "@lexical/code-core";
import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import { useLexicalEditable } from "@lexical/react/useLexicalEditable";
import { $getNodeByKey, $nodesOfType } from "lexical";
import { useLayoutEffect, useState } from "react";
import { createPortal } from "react-dom";

import { CopyTextButton } from "../Button/CopyTextButton";
import { Select } from "../Select/Select";
import { markdownCodeLanguages, markdownLanguage } from "./markdownLanguages";

interface Block {
    key: string;
    header: Element;
    language: string;
    text: string;
}

/** Render each editable code block's controls in its own non-editable header.
 * @returns Portals anchored inside the associated blocks.
 */
export function MarkdownCodeLanguage() {
    const [editor] = useLexicalComposerContext();
    const editable = useLexicalEditable();
    const [blocks, setBlocks] = useState<Block[]>([]);
    useLayoutEffect(() => {
        const sync = () =>
            editor.read(() => {
                const next: Block[] = [];
                for (const node of $nodesOfType(CodeNode)) {
                    const key = node.getKey();
                    const header = editor.getElementByKey(key)?.firstElementChild;
                    if (header?.classList.contains("markdown-code-actions"))
                        next.push({
                            key,
                            header,
                            language: markdownLanguage(node.getLanguage() ?? ""),
                            text: node.getTextContent(),
                        });
                }
                setBlocks((previous) =>
                    next.length === previous.length &&
                    next.every(
                        (v, i) =>
                            v.header === previous[i]?.header &&
                            v.text === previous[i]?.text &&
                            v.language === previous[i]?.language
                    )
                        ? previous
                        : next
                );
            });
        sync();
        return editor.registerUpdateListener(({ dirtyElements, dirtyLeaves }) => {
            if (dirtyElements.size > 0 || dirtyLeaves.size > 0) sync();
        });
    }, [editor]);
    return blocks.map(({ key, header, language, text }) =>
        createPortal(
            <>
                <Select
                    compact
                    label="Code language"
                    disabled={!editable}
                    value={language}
                    options={[...new Set(["", ...markdownCodeLanguages, language])].map(
                        (value) => ({ value, label: value || "Plain text" })
                    )}
                    onChange={(value) => {
                        if (!editor.isEditable()) return;
                        editor.update(() => {
                            const node = $getNodeByKey(key);
                            if ($isCodeNode(node)) {
                                node.setLanguage(value || undefined);
                                node.selectEnd();
                            }
                        });
                        editor.focus();
                    }}
                />
                <CopyTextButton
                    text={text}
                    label={`Copy ${language || "code"} block`}
                    iconOnly
                />
            </>,
            header,
            key
        )
    );
}
