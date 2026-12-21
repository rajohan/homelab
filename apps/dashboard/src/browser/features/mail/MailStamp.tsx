import { Timestamp } from "@homelab/ui";
import { ChevronDown, Flag, Star } from "lucide-react";

import type { MailRowData } from "./MailRow";

/** Keep the date directly under the sender or the destination of outgoing mail.
 * @returns A single sender line with a separate timestamp.
 */
export function MailStamp({
    message,
    compact = false,
}: {
    readonly message: Omit<MailRowData, "preview">;
    readonly compact?: boolean;
}) {
    const sender =
        compact && message.sent
            ? "To " + (message.to.join(", ") || "recipients")
            : message.from;
    return (
        <span className="flex min-w-0 flex-col items-start gap-0.5 self-center">
            <span className="flex w-full min-w-0 items-start gap-1.5 @max-[14rem]/mail-item:gap-1">
                {message.unread && (
                    <span className="mt-1.5 size-2 shrink-0 rounded-full bg-accent-400">
                        <span className="sr-only">Unread</span>
                    </span>
                )}
                <bdi
                    title={sender}
                    className={`min-w-0 truncate ${message.unread || !compact ? "font-semibold text-primary-50" : "font-medium text-primary-200"}`}
                >
                    {sender}
                </bdi>
                {compact && message.starred && (
                    <Star
                        aria-label="Starred"
                        size={14}
                        className="mt-0.5 shrink-0 fill-current text-amber-300"
                    />
                )}
                {message.important && (
                    <Flag
                        aria-label="Important"
                        size={13}
                        className="mt-0.5 shrink-0 fill-current text-accent-300"
                    />
                )}
                {!compact && (
                    <ChevronDown
                        aria-hidden="true"
                        size={15}
                        className="mt-0.5 shrink-0 transition-transform group-aria-expanded/envelope:rotate-180 motion-reduce:transition-none"
                    />
                )}
            </span>
            <Timestamp value={message.timestamp} className="text-xs text-primary-400" />
        </span>
    );
}
