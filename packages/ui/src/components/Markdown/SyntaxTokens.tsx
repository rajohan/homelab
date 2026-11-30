import { codeHighlightClasses, type SyntaxToken } from "./markdownCodeTokens";

/** Paint escaped source fragments with the same Okaidia classes as editable code.
 * @returns Inline source that can be laid out as a full block or individual patch rows.
 */
export function SyntaxTokens({
    tokens,
    language,
}: {
    readonly tokens: readonly SyntaxToken[];
    readonly language: string;
}) {
    return (
        <span className={language.toLowerCase() === "css" ? "language-css" : undefined}>
            {tokens.map(({ text, kind, offset }) =>
                kind ? (
                    <span key={offset} className={codeHighlightClasses[kind]}>
                        {text}
                    </span>
                ) : (
                    text
                )
            )}
        </span>
    );
}
