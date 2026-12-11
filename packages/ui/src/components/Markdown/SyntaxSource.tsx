import { markdownCodeTokens } from "./markdownCodeTokens";
import { SyntaxTokens } from "./SyntaxTokens";

/** Render stored source using the Markdown editor's tokenizer, type and palette.
 * @returns An escaped code block, including for unsupported languages.
 */
export function SyntaxSource({
    source,
    language,
}: {
    readonly source: string;
    readonly language: string;
}) {
    return (
        // The box around it scrolls both ways, so its horizontal scrollbar stays in view
        // however long the source is. One on these lines would sit below the last of them.
        <pre className="markdown-code-lines m-0 w-max min-w-full overflow-visible">
            <code>
                <SyntaxTokens
                    language={language}
                    tokens={markdownCodeTokens(source, language)}
                />
            </code>
        </pre>
    );
}
