import { Popover, Timestamp } from "@homelab/ui";
import { ChevronDown } from "lucide-react";

import { MailActions, type MailControls } from "./MailActions";
import { MailStamp } from "./MailStamp";
import type { Letter } from "./MailThread";

/** Keep headers compact without hiding the address behind a pointer-only tooltip.
 * @returns A selectable envelope on demand, including any distinct reply address.
 */
export function MailHeader({
    message,
    controls,
}: {
    readonly message: Letter;
    readonly controls: MailControls | undefined;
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
        <header className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-start gap-x-2 gap-y-1 border-b border-primary-700 pb-3">
            <Popover
                anchor="bottom start"
                label={"Message details from " + message.from}
                triggerStyle="label"
                triggerClassName="group/envelope -ms-1.5 min-h-11 min-w-0 justify-start gap-1 px-1.5 py-0.5 text-left text-sm sm:min-h-11"
                panelClassName="w-[min(29rem,calc(100vw-1rem))]"
                trigger={
                    <>
                        <MailStamp message={message} />
                        <ChevronDown
                            aria-hidden="true"
                            size={15}
                            className="mt-0.5 shrink-0 self-start transition-transform group-aria-expanded/envelope:rotate-180 motion-reduce:transition-none"
                        />
                    </>
                }
            >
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
                </section>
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
