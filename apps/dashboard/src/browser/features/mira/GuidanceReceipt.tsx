import type { MiraMessage } from "@homelab/contracts/mira";
import { CheckCheck, CircleStop, Clock3, Forward, LoaderCircle } from "lucide-react";

const states = {
    pending: [Clock3, "Queued", "Waiting for the agent to take this message."],
    sending: [LoaderCircle, "Sending", "Waiting for the provider to confirm receipt."],
    delivered: [
        CheckCheck,
        "Received",
        "The provider accepted this message during the run.",
    ],
    continued: [Forward, "Next turn", "This message started a new turn in this chat."],
    stopped: [
        CircleStop,
        "Stopped",
        "Delivery was not confirmed. Check the conversation before resending.",
    ],
} as const;

/** Show the delivery recorded for an operator message sent during a run.
 * @param props.message - The original message, including any attachments queued for a later turn.
 * @returns A short acknowledgement, or nothing for an ordinary message.
 */
export function GuidanceReceipt({ message }: { readonly message: MiraMessage }) {
    const state = message.delivery?.state;
    if (!state) return null;
    const [Icon, label, explanation] = states[state];
    const waitingForFiles = state === "pending" && message.attachmentIds.length > 0;
    return (
        <span
            data-delivery={state}
            title={
                waitingForFiles
                    ? "Messages with attachments wait for the next turn."
                    : explanation
            }
            className="inline-flex shrink-0 items-center gap-1 text-xs font-medium text-primary-300 data-[delivery=delivered]:text-accent-300 data-[delivery=stopped]:text-amber-300"
        >
            <Icon
                size={14}
                aria-hidden="true"
                className={state === "sending" ? "motion-safe:animate-spin" : ""}
            />
            {waitingForFiles ? "Queued with files" : label}
        </span>
    );
}
