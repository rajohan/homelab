import type { ReactNode } from "react";

/** Keep history at the leading edge and actions at the trailing edge of the chat pane.
 * @returns The shared header for a new or existing conversation.
 */
export function ChatHeader({
    title,
    historyControl,
    details,
    children,
}: {
    readonly title: string;
    readonly historyControl: ReactNode;
    readonly details?: ReactNode;
    readonly children: ReactNode;
}) {
    return (
        <header className="@container/chat-header shrink-0 border-b border-primary-700">
            <div
                className={`min-h-chat-header grid grid-cols-[auto_minmax(0,1fr)_auto] items-center px-3 py-1 sm:px-4 ${details ? "grid-rows-[auto_auto]" : ""}`}
            >
                <div className="col-start-1 row-start-1 flex [&>button]:me-1">
                    {historyControl}
                </div>
                <h1
                    title={title}
                    className="col-start-2 row-start-1 min-w-0 truncate pe-2 text-base font-semibold tracking-tight text-primary-50 @min-[34rem]/chat-header:text-lg"
                >
                    {title}
                </h1>
                {/* The details start under the history icon on a narrow header and under the
                    title on a wide one, running on under the controls: each item's inset lines
                    its icon up with them. */}
                {details && (
                    <div className="col-span-full row-start-2 ms-1.5 flex min-w-0 flex-wrap items-center gap-x-1 @min-[34rem]/chat-header:col-span-2 @min-[34rem]/chat-header:col-start-2 @min-[34rem]/chat-header:-ms-1.5 [&>div]:max-w-full">
                        {details}
                    </div>
                )}
                {/* The controls share the title's row, as the history control does. */}
                <div className="col-start-3 row-start-1 flex items-center">
                    {children}
                </div>
            </div>
        </header>
    );
}
