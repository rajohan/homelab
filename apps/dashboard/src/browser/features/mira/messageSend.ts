import { chatCommand } from "./chatCommands";

/** The longest message the composer sends. */
export const MESSAGE_LIMIT = 32_000;

/**
 * Whether a run holds the composer: while it runs, only a manual run's own chat may add
 * guidance, and not once it is being stopped.
 * @param run - Whether a run is active, whether it takes guidance, and whether a stop is
 * requested or on its way.
 * @returns True while a message cannot go out until the run finishes.
 */
export function sendBlocked(run: {
    readonly active: boolean;
    readonly steerable: boolean;
    readonly stopping: boolean;
    readonly stopPending: boolean;
}): boolean {
    return run.active && (run.stopping || run.stopPending || !run.steerable);
}

/**
 * Whether the draft can be sent now: the composer's Send and a failed send's Try again ask
 * the same.
 * @param draft - The draft's text, whether an attachment is still uploading or a message is
 * on its way, and whether a run holds the composer.
 * @returns True when the message may go out.
 */
export function canSendMessage(draft: {
    readonly text: string;
    readonly uploading: boolean;
    readonly sending: boolean;
    readonly blocked: boolean;
}): boolean {
    return (
        Boolean(draft.text.trim()) &&
        chatCommand(draft.text)?.goal !== "" &&
        draft.text.length <= MESSAGE_LIMIT &&
        !draft.blocked &&
        !draft.uploading &&
        !draft.sending
    );
}
