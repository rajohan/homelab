import { codeHighlightClasses, markdownCodeTokens } from "./markdownCodeTokens";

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
                <span
                    className={
                        language.toLowerCase() === "css" ? "language-css" : undefined
                    }
                >
                    {markdownCodeTokens(source, language).map(({ text, kind, offset }) =>
                        kind ? (
                            <span key={offset} className={codeHighlightClasses[kind]}>
                                {text}
                            </span>
                        ) : (
                            text
                        )
                    )}
                </span>
            </code>
        </pre>
    );
}
