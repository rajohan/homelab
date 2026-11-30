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
        <pre className="markdown-code-lines m-0">
            <code>
                <SyntaxTokens
                    language={language}
                    tokens={markdownCodeTokens(source, language)}
                />
            </code>
        </pre>
    );
}
