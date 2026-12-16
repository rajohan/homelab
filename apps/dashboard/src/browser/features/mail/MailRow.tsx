import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { OpenArrow } from "@homelab/ui";
import { useId } from "react";

import { MailActions, type MailControls } from "./MailActions";
import { MailStamp } from "./MailStamp";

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
    const preview = useId();
    return (
        <div className="@container/mail-item relative border-b border-primary-700/70">
            <div className="group/mail-row mail-row grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-2 gap-y-1 py-3 ps-4 pe-3 transition-colors has-[>button:hover]:bg-white/5 motion-reduce:transition-none @min-[29rem]/mail-item:px-5">
                <button
                    id={"mail-" + row.messageId}
                    type="button"
                    aria-current={active || undefined}
                    aria-describedby={row.preview ? preview : undefined}
                    onClick={onOpen}
                    className="col-span-full row-span-2 row-start-1 grid min-w-0 cursor-pointer grid-cols-subgrid grid-rows-subgrid items-center text-left text-sm outline-none after:absolute after:inset-0 focus-visible:after:outline-2 focus-visible:after:-outline-offset-2 focus-visible:after:outline-accent-300"
                >
                    <MailStamp message={row} compact />
                    <bdi className="col-span-full mt-1 line-clamp-2 font-medium wrap-anywhere">
                        {row.subject || "(No subject)"}
                    </bdi>
                </button>
                <div className="pointer-events-none relative col-start-2 row-start-1 flex items-center gap-1">
                    {controls && (
                        <div className="pointer-events-auto relative">
                            <MailActions message={row} controls={controls} compact />
                        </div>
                    )}
                    <OpenArrow className="me-0.5 text-primary-400 group-has-[>button:focus-visible]/mail-row:text-accent-300 group-has-[>button:hover]/mail-row:translate-x-0.5 group-has-[>button:hover]/mail-row:text-accent-300" />
                </div>
                {row.preview && (
                    <bdi
                        id={preview}
                        className="pointer-events-none col-span-full line-clamp-2 text-sm wrap-anywhere text-primary-400 @min-[29rem]/mail-item:line-clamp-1"
                    >
                        {row.preview}
                    </bdi>
                )}
            </div>
        </div>
    );
}
