import type { IdentityClient } from "@homelab/ui/identity/client";
import type { QueryClient } from "@tanstack/react-query";

import { api, requiresStepUp } from "../../../api/client";
import type { SpokenLine } from "./callTranscript";

/** Keep only text waiting for a server receipt. Never persist audio or video. */
export class CallNotes {
    private readonly conversationId: string;
    private readonly queries: QueryClient;
    private readonly pending: SpokenLine[] = [];
    private saving = Promise.resolve(true);

    /** Prepare a writer for one chat after the operator opts in.
     * @param conversationId - The original thread.
     * @param queries - Shared query cache to refresh after saving.
     */
    constructor(conversationId: string, queries: QueryClient) {
        this.conversationId = conversationId;
        this.queries = queries;
    }

    /** Queue one complete message with its stable ID.
     * @param line - Words from a single speaker.
     */
    append = (line: SpokenLine) => {
        this.pending.push(line);
    };

    /** Save in order. A retry after a lost acknowledgement sends the same message IDs.
     * @param signal - Stop on sign-out or cancellation.
     * @param retry - Request fresh verification only on explicit retry.
     * @returns True once every line has a receipt.
     */
    save(signal: AbortSignal, retry?: IdentityClient) {
        if (this.pending.length === 0) return Promise.resolve(true);
        this.saving = this.saving.then(() => this.write(signal, retry));
        return this.saving;
    }

    private async write(signal: AbortSignal, retry?: IdentityClient) {
        let changed = false;
        try {
            while (this.pending.length > 0) {
                signal.throwIfAborted();
                // Limit both message count and request bytes for long speeches.
                const lines: SpokenLine[] = [];
                let size = 0;
                for (const line of this.pending) {
                    size += line.text.length;
                    if (lines.length === 32 || size > 48_000) break;
                    lines.push(line);
                }
                if (lines.length === 0) return false;
                const send = (proof: AbortSignal) =>
                    api.mira.voice.transcript.mutate(
                        {
                            conversationId: this.conversationId,
                            lines: [lines[0]!, ...lines.slice(1)],
                        },
                        {
                            signal: AbortSignal.any([
                                proof,
                                signal,
                                AbortSignal.timeout(12_000),
                            ]),
                        }
                    );
                await (retry
                    ? retry.verifiedOperation(send, requiresStepUp, signal)
                    : send(signal));
                this.pending.splice(0, lines.length);
                changed = true;
            }
            return true;
        } catch {
            return false;
        } finally {
            if (changed)
                for (const key of [
                    ["conversation", this.conversationId],
                    ["conversations"],
                ])
                    void this.queries.invalidateQueries({
                        queryKey: ["operations", "mira", ...key],
                    });
        }
    }
}
