import type { ReactNode } from "react";

/** Keep history at the leading edge and actions at the trailing edge of the chat pane.
 * @returns The shared header for a new or existing conversation.
 */
export function ChatHeader({
    title,
    compact = false,
    historyControl,
    speakers,
    tools,
    children,
}: {
    readonly title: string;
    readonly compact?: boolean;
    readonly historyControl: ReactNode;
    readonly speakers: ReactNode;
    readonly tools: ReactNode;
    readonly children: ReactNode;
}) {
    if (compact)
        return (
            <div className="@container/chat-tools flex w-full shrink-0 items-center gap-1 border-b border-primary-700 bg-surface-heading px-3 py-1.5 text-xs [&>div]:min-w-0">
                {tools}
            </div>
        );
    return (
        <header className="@container/chat-header shrink-0 border-b border-primary-700 bg-surface-heading">
            <div className="chat-header-grid min-h-chat-header grid grid-cols-[auto_minmax(0,1fr)_auto] grid-rows-[auto_auto] items-center px-3 py-1.5 sm:px-4 @max-[21rem]/chat-header:px-1.5">
                <div className="col-start-1 row-start-1 flex [&>button]:me-1">
                    {historyControl}
                </div>
                <h1
                    title={title}
                    className="col-start-2 row-start-1 min-w-0 pe-2 text-base font-semibold tracking-tight text-primary-50 @max-[24rem]/chat-header:line-clamp-2 @max-[24rem]/chat-header:text-sm @max-[24rem]/chat-header:wrap-anywhere @min-[24rem]/chat-header:truncate @min-[34rem]/chat-header:text-lg"
                >
                    {title}
                </h1>
                {/* The details start under the history icon on a narrow header and under the
                    title on a wide one, running on under the controls: each item's inset lines
                    its icon up with them. */}
                <div className="col-span-full row-start-2 ms-1.5 flex min-w-0 flex-wrap items-center gap-x-1 @min-[34rem]/chat-header:col-span-2 @min-[34rem]/chat-header:col-start-2 @min-[34rem]/chat-header:-ms-1.5 [&>div]:max-w-full">
                    {speakers}
                    <div className="@container/chat-tools flex min-w-36 flex-1 items-center gap-x-1 [&>div]:max-w-full [&>div:not(:first-child)]:shrink-0">
                        {tools}
                    </div>
                </div>
                {/* The controls share the title's row, as the history control does. */}
                <div className="col-start-3 row-start-1 flex items-center gap-1">
                    {children}
                </div>
            </div>
        </header>
    );
}
