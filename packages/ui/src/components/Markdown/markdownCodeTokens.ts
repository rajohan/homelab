import { $createCodeHighlightNode } from "@lexical/code-core";
import {
    isCodeLanguageLoaded,
    PrismTokenizer,
    type Tokenizer,
} from "@lexical/code-prism";
import {
    $createLineBreakNode,
    $createTabNode,
    type LexicalNode,
    tokenizeRawText,
} from "lexical";
import "prismjs/components/prism-bash.js";
import "prismjs/components/prism-csharp.js";
import "prismjs/components/prism-diff.js";
import "prismjs/components/prism-docker.js";
import "prismjs/components/prism-go.js";
import "prismjs/components/prism-ini.js";
import "prismjs/components/prism-json.js";
import "prismjs/components/prism-markdown.js";
import "prismjs/components/prism-powershell.js";
import "prismjs/components/prism-python.js";
import "prismjs/components/prism-rust.js";
import "prismjs/components/prism-sql.js";
import "prismjs/components/prism-typescript.js";
import "prismjs/components/prism-yaml.js";

import { markdownLanguage } from "./markdownLanguages";

// Lexical's flat highlight nodes use the innermost token or alias styled by Okaidia.
const tokenKinds = [
    "comment",
    "prolog",
    "doctype",
    "cdata",
    "punctuation",
    "namespace",
    "property",
    "tag",
    "constant",
    "symbol",
    "deleted",
    "boolean",
    "number",
    "selector",
    "attr-name",
    "string",
    "char",
    "builtin",
    "inserted",
    "operator",
    "entity",
    "url",
    "variable",
    "atrule",
    "attr-value",
    "function",
    "class-name",
    "keyword",
    "regex",
    "important",
    "bold",
    "italic",
];
export const codeHighlightClasses: Record<string, string> = Object.fromEntries(
    tokenKinds.map((kind) => [kind, "token " + kind])
);
type Stream = ReturnType<Tokenizer["tokenize"]>;
export interface SyntaxToken {
    text: string;
    kind: string | undefined;
    offset: number;
}

/** Tokenize editable and saved code identically, preserving whitespace and plain-text fallbacks.
 * @param code - Exact source text to display.
 * @param language - Fence label, canonical name or alias.
 * @returns Flat tokens with stable source offsets.
 */
export function markdownCodeTokens(code: string, language: string): SyntaxToken[] {
    const name = markdownLanguage(language);
    if (!name || code.length > 32_000 || !isCodeLanguageLoaded(name))
        return [{ text: code, kind: undefined, offset: 0 }];
    const pieces: SyntaxToken[] = [];
    let offset = 0;
    function flatten(stream: Stream, kind?: string) {
        for (const entry of stream) {
            if (typeof entry === "string") {
                if (entry) {
                    pieces.push({ text: entry, kind, offset });
                    offset += entry.length;
                }
            } else {
                const alias = Array.isArray(entry.alias)
                    ? entry.alias.find((k) => Object.hasOwn(codeHighlightClasses, k))
                    : entry.alias;
                let role = kind;
                if (Object.hasOwn(codeHighlightClasses, entry.type)) role = entry.type;
                else if (alias && Object.hasOwn(codeHighlightClasses, alias))
                    role = alias;
                flatten(
                    Array.isArray(entry.content) ? entry.content : [entry.content],
                    role
                );
            }
        }
    }
    flatten(PrismTokenizer.tokenize(code, name));
    return pieces;
}

/** Use Lexical's selection-preserving code updates with the shared Markdown tokens. */
export const markdownTokenizer: Tokenizer = {
    ...PrismTokenizer,
    defaultLanguage: null,
    /** Map shared token spans to editable text, tab and line-break nodes.
     * @param node - The code block being updated.
     * @param language - Its selected syntax.
     * @returns Flat Lexical children for the block.
     */
    $tokenize(node, language) {
        const result: LexicalNode[] = [];
        for (const { text, kind } of markdownCodeTokens(
            node.getTextContent(),
            language ?? ""
        ))
            tokenizeRawText(text, {
                text: (part) => result.push($createCodeHighlightNode(part, kind)),
                tab: () => result.push($createTabNode()),
                linebreak: () => result.push($createLineBreakNode()),
            });
        return result;
    },
};
