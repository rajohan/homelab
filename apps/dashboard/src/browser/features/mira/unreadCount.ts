/** The most unread messages shown as a number; the server counts each conversation up to
 * one more. */
const SHOWN = 99;

/**
 * An unread count as badges and accessible names show it.
 * @param count - Unread messages, as the server counts them.
 * @returns Such as `3`, or `99+` above 99.
 */
export function unreadCount(count: number): string {
    return count > SHOWN ? `${SHOWN}+` : String(count);
}

/**
 * Whether a message can be unread: a completed message from Mira or an agent, never one
 * the operator wrote.
 * @param message - A message as the transcript lists it.
 * @param message.role - Who wrote it: the operator or an agent passing it on, or a reply.
 * @param message.state - Whether it completed.
 * @param message.speechId - Speech the operator heard during a call.
 * @param message.sender - The agent that passed a message on; the operator's have none.
 * @returns True when the server would count it as unread after the read marker.
 */
export function countsAsUnread(message: {
    readonly role: string;
    readonly state: string;
    readonly speechId?: string | null | undefined;
    readonly sender?: string | null | undefined;
}): boolean {
    return (
        message.state === "completed" &&
        !message.speechId &&
        (message.role === "assistant" || Boolean(message.sender))
    );
}
