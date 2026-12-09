import { Link } from "@tanstack/react-router";

/** One conversation in the sidebar.
 * @returns A link that opens the conversation and marks it when it is open.
 */
export function ConversationLink({
    chat,
    selected,
    onSelect,
    compact = false,
}: {
    readonly chat: { readonly id: string; readonly title: string };
    readonly selected?: string | undefined;
    readonly onSelect?: (() => void) | undefined;
    readonly compact?: boolean;
}) {
    const current = selected === chat.id;
    return (
        <Link
            title={chat.title}
            to="/mira/$conversationId"
            params={{ conversationId: chat.id }}
            onClick={onSelect}
            aria-current={current ? "page" : undefined}
            className={`flex items-center justify-between gap-3 rounded-lg px-2.5 text-sm transition-colors ${compact ? "min-h-9 py-1.5" : "min-h-11 py-2"} ${current ? "bg-primary-700 text-primary-50" : "text-primary-300 hover:bg-primary-800 hover:text-primary-50"}`}
        >
            <span
                className={`min-w-0 font-medium wrap-anywhere ${compact ? "truncate" : "line-clamp-2"}`}
            >
                {chat.title}
            </span>
        </Link>
    );
}
