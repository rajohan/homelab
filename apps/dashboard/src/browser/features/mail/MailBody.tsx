import { EmptyState, MessageHtml } from "@homelab/ui";

/** Distinguish an empty message from sender-provided text and passive formatting.
 * @returns A body that never interprets plain text as markup.
 */
export function MailBody({
    text,
    html,
}: {
    readonly text: string;
    readonly html?: string | null | undefined;
}) {
    const plain = text.trim() ? (
        <div dir="auto" className="leading-relaxed whitespace-pre-wrap">
            {text}
        </div>
    ) : (
        <EmptyState message="No message text." className="px-3 py-2.5 text-start" />
    );
    if (html)
        return (
            <MessageHtml fallback={text.trim() ? plain : undefined}>{html}</MessageHtml>
        );
    return plain;
}
