import { Button } from "@homelab/ui";
import { ChevronsDown, ChevronsUp } from "lucide-react";
import { useState } from "react";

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
}: {
    readonly message: Letter;
    readonly controls: MailControls | undefined;
}) {
    const [plainText, setPlainText] = useState(false);
    const [expanded, setExpanded] = useState(false);
    const text = message.content;
    const html = plainText ? null : message.html;
    const large = (html || text).length > automaticLength;
    return (
        <>
            <MailHeader
                message={message}
                controls={controls}
                plain={plainText}
                onToggle={() => setPlainText(!plainText)}
            />
            {large && (
                <Button
                    size="sm"
                    variant="secondary"
                    icon={expanded ? ChevronsUp : ChevronsDown}
                    aria-expanded={expanded}
                    onClick={() => setExpanded(!expanded)}
                >
                    {expanded ? "Collapse message" : "Show full message"}
                </Button>
            )}
            {large && !expanded && text.trim() && (
                <div
                    dir="auto"
                    className="line-clamp-6 leading-relaxed whitespace-pre-wrap"
                >
                    {text.slice(0, 2048).toWellFormed()}
                </div>
            )}
            {(!large || expanded) && <MailBody text={text} html={html} />}
        </>
    );
}
