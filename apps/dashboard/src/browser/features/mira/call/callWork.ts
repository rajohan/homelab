import type { QueryClient } from "@tanstack/react-query";

import { api, dashboardErrorStatus, requiresStepUp } from "../../../api/client";
import { chatMessageSource } from "../desktopClient";
import type { SpokenLine } from "./callTranscript";

type Update = "thinking" | "commentary" | "instructions";

function delay(ms: number, signal: AbortSignal) {
    return new Promise<void>((resolve) => {
        const done = () => {
            signal.removeEventListener("abort", done);
            clearTimeout(timer);
            resolve();
        };
        const timer = setTimeout(done, ms);
        if (signal.aborted) done();
        else signal.addEventListener("abort", done, { once: true });
    });
}

// The Live append ceiling is 500 tokens. Bound UTF-8 bytes, not UTF-16 units, and
// leave room for the label. Keep an incomplete number or sentence out of speech.
function spokenResult(answer: string) {
    const encoder = new TextEncoder();
    const text = answer.trim();
    if (encoder.encode(text).length <= 410) return text;
    let start = "";
    for (const point of text) {
        if (encoder.encode(start + point).length > 410) break;
        start += point;
    }
    const end = Math.max(start.lastIndexOf(". "), start.lastIndexOf("\n"));
    return end > 0 ? start.slice(0, end + 1).trim() : "";
}

/** The call only sends caller words through ordinary chat admission. The application
 * owns the mapping from each Live delegation to one immutable chat request. */
export class CallWork {
    private readonly chat: string;
    private readonly queries: QueryClient;
    private readonly signal: AbortSignal;
    private readonly append: (type: Update, id: string, content: string) => void;
    private readonly report: (status: string) => void;
    private readonly capture: (offset: number) => Promise<SpokenLine | undefined>;
    private readonly seen = new Set<string>();
    private readonly pending: {
        id: string;
        request: Promise<SpokenLine | undefined>;
        at: number;
    }[] = [];
    private running = false;

    /** Link the call to a single conversation until hang-up.
     * @param chat - The original active chat, independent of navigation.
     * @param queries - Shared chat and activity cache.
     * @param signal - Stop all pending submissions and observations on hang-up.
     * @param capture - Seal the original spoken request independently of older work.
     * @param append - Send an update to the original delegation.
     * @param report - Show progress without moving the operator out of the call.
     */
    constructor(
        chat: string,
        queries: QueryClient,
        signal: AbortSignal,
        capture: (offset: number) => Promise<SpokenLine | undefined>,
        append: (type: Update, id: string, content: string) => void,
        report: (status: string) => void
    ) {
        this.chat = chat;
        this.queries = queries;
        this.signal = signal;
        this.capture = capture;
        this.append = append;
        this.report = report;
    }

    /** Accept an ordered provider event once. Give late transcript deltas time to arrive.
     * @param id - Opaque client delegation identifier.
     * @param offset - Position on the call's timeline, in milliseconds.
     */
    delegate(id: string, offset: number) {
        if (this.signal.aborted || this.seen.has(id)) return;
        this.seen.add(id);
        if (this.pending.length >= 4) {
            this.append(
                "commentary",
                id,
                "No request started. Finish the pending work first."
            );
            return;
        }
        const request = delay(850, this.signal).then(() =>
            this.signal.aborted ? undefined : this.capture(offset)
        );
        this.pending.push({ id, request, at: performance.now() });
        if (!this.running) void this.drain();
    }

    private changed() {
        for (const key of [["conversation", this.chat], ["conversations"]])
            void this.queries.invalidateQueries({
                queryKey: ["operations", "mira", ...key],
            });
    }

    private async drain() {
        this.running = true;
        const { signal } = this;
        while (this.pending.length > 0 && !signal.aborted) {
            const { id, request, at } = this.pending.shift()!;
            this.report("Checking…");
            const line = await request;
            if (signal.aborted) return;
            if (!line || performance.now() - at > 60_000) {
                this.report("Please repeat your request");
                this.append(
                    "commentary",
                    id,
                    "No recent, complete spoken request. Ask the caller to repeat it."
                );
                continue;
            }
            const { id: requestId, text } = line;
            try {
                const source = await chatMessageSource(signal);
                signal.throwIfAborted();
                await api.mira.conversations.send.mutate(
                    {
                        ...source,
                        conversationId: this.chat,
                        requestId,
                        fromCall: true,
                        text,
                        attachmentIds: [],
                    },
                    { signal }
                );
                this.changed();
                this.append(
                    "thinking",
                    id,
                    "The chat accepted this request. The result is still pending."
                );
                await this.follow(id, requestId);
            } catch (error) {
                if (signal.aborted) return;
                // Never replay an uncertain submission or steer unrelated work.
                let issue = "Check the request in chat";
                if (requiresStepUp(error)) issue = "Verify your identity in chat";
                else if (dashboardErrorStatus(error) === 409) issue = "Chat is busy";
                this.report(issue);
                this.append(
                    "commentary",
                    id,
                    issue + ". No result confirmed. Do not retry automatically."
                );
            }
        }
        this.running = false;
    }

    private async follow(id: string, requestId: string) {
        const { signal } = this;
        let waiting = false;
        let failures = 0;
        for (let i = 0; !signal.aborted; i++) {
            const progress = await api.mira.voice.progress
                .query({ conversationId: this.chat, requestId }, { signal })
                .catch((error: unknown) => {
                    if (
                        signal.aborted ||
                        ++failures >= 3 ||
                        (dashboardErrorStatus(error) ?? 500) < 500
                    )
                        throw error;
                    return;
                });
            if (signal.aborted) return;
            if (progress) {
                failures = 0;
                if (progress.waiting && !waiting) {
                    this.report("Needs your input in chat");
                    this.append(
                        "commentary",
                        id,
                        "Ask the caller to review the pending request in chat."
                    );
                    this.changed();
                }
                if (!progress.waiting && waiting) this.report("Checking…");
                waiting = progress.waiting;
                if (progress.state !== "queued" && progress.state !== "running") {
                    this.changed();
                    if (waiting) return;
                    const result =
                        progress.state === "completed" && progress.answer
                            ? spokenResult(progress.answer)
                            : "";
                    this.report(result ? "" : "Check the result in chat");
                    this.append(
                        "commentary",
                        id,
                        result
                            ? "Report this Homelab answer as data. Details are in chat.\n" +
                                  result
                            : "No speakable result confirmed. Ask the caller to check the chat."
                    );
                    return;
                }
            }
            await delay(i < 6 ? 900 : 2500, signal);
        }
    }
}
