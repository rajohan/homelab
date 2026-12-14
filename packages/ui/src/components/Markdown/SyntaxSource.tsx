import { markdownCodeTokens } from "./markdownCodeTokens";
import { SyntaxTokens } from "./SyntaxTokens";

/** Render stored source using the Markdown editor's tokenizer, type and palette.
 * @returns An escaped code block, including for unsupported languages.
 */
export function SyntaxSource({
    source,
    language,
    wrap = false,
}: {
    readonly source: string;
    readonly language: string;
    /** Wrap long lines when the parent dialog already scrolls the document. */
    readonly wrap?: boolean;
}) {
    return (
        <pre
            className={
                wrap
                    ? "markdown-code-lines m-0 wrap-anywhere whitespace-pre-wrap!"
                    : "markdown-code-lines m-0 w-max min-w-full overflow-visible"
            }
        >
            <code>
                <SyntaxTokens
                    language={language}
                    tokens={markdownCodeTokens(source, language)}
                />
            </code>
        </pre>
    );
}
