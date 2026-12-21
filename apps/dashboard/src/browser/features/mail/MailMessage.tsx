import { Button, Card } from "@homelab/ui";
import { ChevronsDown, ChevronsUp, Reply } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";

import type { MailControls } from "./MailActions";
import { MailBody } from "./MailBody";
import { MailHeader } from "./MailHeader";
import type { Letter } from "./MailThread";

// Defer unusually large documents. Never feed a partial tag to the HTML reader.
const automaticLength = 160_000;

/** Keep the chosen format and expanded view local to one received or sent message.
 * @returns Envelope controls and a bounded preview or the complete original body.
 */
export function MailMessage({
    message,
    controls,
    onReply,
    children,
}: {
    readonly message: Letter;
    readonly controls: MailControls | undefined;
    readonly onReply: (() => void) | undefined;
    readonly children: ReactNode;
}) {
    const [plainText, setPlainText] = useState(false);
    const [expanded, setExpanded] = useState(false);
    const body = useRef<HTMLDivElement>(null);
    const text = message.content;
    const html = plainText ? null : message.html;
    const large = (html || text).length > automaticLength;
    return (
        <Card className="@container/mail-item space-y-3 text-sm wrap-anywhere">
            <MailHeader
                message={message}
                controls={controls}
                plain={plainText}
                onToggle={() => setPlainText(!plainText)}
            />
            <div ref={body} tabIndex={-1} className="outline-none empty:hidden">
                {large && !expanded && text.trim() && (
                    <div
                        dir="auto"
                        className="line-clamp-6 leading-relaxed whitespace-pre-wrap"
                    >
                        {text.slice(0, 2048).toWellFormed()}
                    </div>
                )}
                {(!large || expanded) && <MailBody text={text} html={html} />}
            </div>
            {children}
            {(large || onReply) && (
                <div className="flex flex-wrap items-center justify-end gap-2">
                    {large && (
                        <Button
                            size="sm"
                            variant="secondary"
                            icon={expanded ? ChevronsUp : ChevronsDown}
                            aria-expanded={expanded}
                            onClick={() => {
                                // Keep reading at the message body when the footer moves.
                                body.current?.focus({ preventScroll: true });
                                body.current?.scrollIntoView({
                                    block: expanded ? "start" : "nearest",
                                });
                                setExpanded(!expanded);
                            }}
                        >
                            <span className="@max-[17rem]/mail-item:hidden">
                                {expanded ? "Collapse message" : "Show full message"}
                            </span>
                            <span className="@min-[17rem]/mail-item:hidden">
                                {expanded ? "Collapse" : "Expand"}
                            </span>
                        </Button>
                    )}
                    {onReply && (
                        <Button
                            size="sm"
                            icon={Reply}
                            onClick={onReply}
                            className={
                                large
                                    ? "@max-[12.5rem]/mail-item:size-11 @max-[12.5rem]/mail-item:p-0"
                                    : undefined
                            }
                        >
                            <span
                                className={
                                    large ? "@max-[12.5rem]/mail-item:sr-only" : undefined
                                }
                            >
                                Reply
                            </span>
                        </Button>
                    )}
                </div>
            )}
        </Card>
    );
}
