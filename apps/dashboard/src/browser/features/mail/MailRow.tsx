import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { Badge, OpenArrow, Timestamp } from "@homelab/ui";
import { Flag, Star } from "lucide-react";

import { MailActions, type MailControls } from "./MailActions";

export type MailRowData = ToolContracts["mira_mail_browse"]["output"]["messages"][number];

/** Keep the conversation link and the individual message actions as separate keyboard targets.
 * @returns Sender, timestamp and subject with an optional preview at the current list width.
 */
export function MailRow({
    row,
    active,
    controls,
    onOpen,
}: {
    readonly row: MailRowData;
    readonly active: boolean;
    readonly controls: MailControls | undefined;
    readonly onOpen: () => void;
}) {
    const sender = row.sent ? "To " + (row.to.join(", ") || "recipients") : row.from;
    return (
        <div className="action-row items-center gap-1 border-b border-primary-700/70 has-[button[aria-current]]:bg-accent-500/10">
            <button
                id={"mail-" + row.messageId}
                type="button"
                aria-current={active || undefined}
                onClick={onOpen}
                className="group flex min-w-0 flex-1 items-center py-3 ps-3 text-left text-sm focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 @min-[28rem]/mail:ps-5"
            >
                <span className="min-w-0 flex-1 space-y-1">
                    <span className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
                        <span className="flex min-w-0 flex-[1_1_14rem] items-center gap-1.5 text-primary-300 @max-[20rem]/mail:flex-wrap">
                            {row.unread && (
                                <Badge tone="info" className="shrink-0">
                                    Unread
                                </Badge>
                            )}
                            {row.starred && (
                                <Star
                                    aria-label="Starred"
                                    size={14}
                                    className="shrink-0 fill-current text-amber-300"
                                />
                            )}
                            {row.important && (
                                <Flag
                                    aria-label="Important"
                                    size={14}
                                    className="shrink-0 fill-current text-accent-300"
                                />
                            )}
                            <bdi
                                title={sender}
                                className="min-w-0 truncate @max-[20rem]/mail:basis-full"
                            >
                                {sender}
                            </bdi>
                        </span>
                        <Timestamp
                            value={row.timestamp}
                            className="text-xs text-primary-400"
                        />
                    </span>
                    <bdi className="line-clamp-2 font-semibold wrap-anywhere">
                        {row.subject || "(No subject)"}
                    </bdi>
                    {row.preview && (
                        <bdi className="line-clamp-2 wrap-anywhere text-primary-400 @min-[33rem]/mail:line-clamp-1">
                            {row.preview}
                        </bdi>
                    )}
                </span>
                <OpenArrow className="text-primary-400 group-hover:text-accent-300 group-focus-visible:text-accent-300" />
            </button>
            {controls && <MailActions message={row} controls={controls} compact />}
        </div>
    );
}
