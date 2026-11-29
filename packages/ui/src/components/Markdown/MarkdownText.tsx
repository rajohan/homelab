import { Markdown } from "./Markdown";

/**
 * Present untrusted Markdown as plain text while retaining paragraph breaks.
 * @returns Phrasing-only content suitable for compact summaries and work notes.
 */
export function MarkdownText({ children }: { readonly children: string }) {
    return <Markdown compact>{children}</Markdown>;
}
