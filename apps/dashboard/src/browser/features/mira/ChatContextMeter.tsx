import { ScrollText } from "lucide-react";

const compact = new Intl.NumberFormat("en", {
    notation: "compact",
    maximumFractionDigits: 1,
});

/** Show how much of the model's context window the conversation used in its latest turn.
 * @returns A compact reading, or nothing before the runtime has reported usage.
 */
export function ChatContextMeter({
    context,
}: {
    readonly context:
        | { readonly tokens: number; readonly window: number | null }
        | null
        | undefined;
}) {
    if (!context) return null;
    const percent =
        context.window && context.window > 0
            ? Math.min(100, Math.round((context.tokens / context.window) * 100))
            : null;
    const used = compact.format(context.tokens);
    const detail =
        percent === null
            ? `${used} tokens in context`
            : `${used} of ${compact.format(context.window ?? 0)} tokens in context`;
    return (
        <span
            title={detail}
            className="inline-flex items-center gap-1.5 px-1.5 text-xs font-medium text-primary-300"
        >
            <ScrollText aria-hidden="true" size={14} />
            <span className="sr-only">{detail}</span>
            <span aria-hidden="true" className="tabular-nums">
                {percent === null ? used : `${percent}%`}
                {/* With too little room the reading keeps its number alone. */}
                <span className="hidden @min-[36rem]/chat-tools:inline">
                    {percent === null ? " tokens" : " context"}
                </span>
            </span>
        </span>
    );
}
