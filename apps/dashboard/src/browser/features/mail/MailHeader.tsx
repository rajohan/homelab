import { Button, Popover, Timestamp } from "@homelab/ui";
import { FileText, LetterText } from "lucide-react";

import { MailActions, type MailControls } from "./MailActions";
import { MailStamp } from "./MailStamp";
import type { Letter } from "./MailThread";

/** Keep headers compact without hiding the address behind a pointer-only tooltip.
 * @returns A selectable envelope on demand, including any distinct reply address.
 */
export function MailHeader({
    message,
    controls,
    plain,
    onToggle,
}: {
    readonly message: Letter;
    readonly controls: MailControls | undefined;
    readonly plain: boolean;
    readonly onToggle: () => void;
}) {
    const routes = [
        ["To", message.to],
        ["Cc", message.cc],
        ["Reply to", message.replyTo],
    ] as const;
    const fields = [
        ["From", message.from],
        ...routes.map(([label, addresses]) => [label, addresses.join("\n")] as const),
        ["Date", <Timestamp key="sent" value={message.timestamp} />],
        ["Subject", message.subject || "(No subject)"],
    ] as const;
    return (
        <header className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-start gap-x-2 gap-y-1 border-b border-primary-700 pb-3 @max-[14rem]/mail-item:gap-x-1">
            <Popover
                anchor="bottom start"
                label={"Message details from " + message.from}
                triggerStyle="label"
                triggerClassName="group/envelope -ms-1.5 h-auto min-h-11 min-w-0 justify-start px-1.5 py-0.5 text-left text-sm @max-[14rem]/mail-item:pe-0"
                layout="inset"
                panelClassName="max-w-[26rem]"
                trigger={<MailStamp message={message} />}
            >
                {({ close }) => (
                    <section
                        aria-label="Message details"
                        tabIndex={0}
                        className="min-h-0 overflow-auto overscroll-contain outline-none focus-visible:ring-2 focus-visible:ring-accent-300"
                    >
                        <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-2 text-sm wrap-anywhere">
                            {fields.map(
                                ([label, value]) =>
                                    value && (
                                        <div key={label} className="contents">
                                            <dt className="text-primary-400">{label}</dt>
                                            <dd className="whitespace-pre-line">
                                                <bdi>{value}</bdi>
                                            </dd>
                                        </div>
                                    )
                            )}
                        </dl>
                        {message.html && message.content.trim() && (
                            <Button
                                size="sm"
                                icon={plain ? LetterText : FileText}
                                className="mt-3"
                                onClick={() => {
                                    close();
                                    onToggle();
                                }}
                            >
                                {plain ? "Show formatted message" : "Show plain text"}
                            </Button>
                        )}
                    </section>
                )}
            </Popover>
            {controls && <MailActions message={message} controls={controls} />}
            <div className="col-span-full space-y-1 text-xs leading-relaxed text-primary-300 empty:hidden">
                {routes.map(
                    ([label, addresses]) =>
                        addresses.length > 0 && (
                            <p key={label} className="truncate">
                                {label} <bdi>{addresses.join(", ")}</bdi>
                            </p>
                        )
                )}
            </div>
        </header>
    );
}
