/**
 * Explain why a clipboard line cannot be safely previewed as terminal text.
 * @param value - The exact text offered for insertion.
 * @returns An issue for the operator, or undefined for plain single-line text.
 */
export function terminalPasteIssue(value: string): string | undefined {
    if (/[\r\n\p{Zl}\p{Zp}]/u.test(value)) return "Insert one line at a time.";
    if (/[\p{Cc}\p{Bidi_Control}]/u.test(value))
        return "Remove control characters before inserting.";
    return undefined;
}
