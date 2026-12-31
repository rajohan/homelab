import { checkProposalQuestionsInput } from "@homelab/contracts/generated/httpValidators";
import type { QueryClient } from "@tanstack/react-query";

import { api, dashboardErrorStatus, requiresStepUp } from "../../../api/client";
import { chatMessageSource } from "../desktopClient";
import { type CallCardState, type CallPrompt, CallReply } from "./callReply";
import type { CallerTurn, Fragment } from "./callTranscript";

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
    private readonly append: (
        type: Update,
        id: string,
        content: string
    ) => string | undefined;
    private readonly report: (status: string, card?: CallCardState) => void;
    private readonly listening: () => boolean;
    private current?:
        | { key: string; stop: AbortController; reply?: CallReply }
        | undefined;
    private through = 0;
    private readonly capture: (offset: number) => Promise<CallerTurn | undefined>;
    private readonly seen = new Set<string>();
    private readonly pending: {
        id: string;
        request: Promise<CallerTurn | undefined>;
        at: number;
    }[] = [];
    private running = false;

    /** Link the call to a single conversation until hang-up.
     * @param chat - The original active chat, independent of navigation.
     * @param queries - Shared chat and activity cache.
     * @param signal - Stop all pending submissions and observations on hang-up.
     * @param capture - Seal the original spoken request independently of older work.
     * @param append - Send an update to the original delegation.
     * @param report - Show progress and any pending card in the call.
     * @param listening - Check microphone and speaker readiness before accepting speech.
     */
    constructor(
        chat: string,
        queries: QueryClient,
        signal: AbortSignal,
        capture: (offset: number) => Promise<CallerTurn | undefined>,
        append: (type: Update, id: string, content: string) => string | undefined,
        report: (status: string, card?: CallCardState) => void,
        listening: () => boolean
    ) {
        this.chat = chat;
        this.queries = queries;
        this.signal = signal;
        this.capture = capture;
        this.append = append;
        this.report = report;
        this.listening = listening;
    }

    /** Record transcript timing without giving the voice model a decision endpoint.
     * @param caller - True for input from the microphone.
     * @param fragment - Timestamped speech on the call's own timeline.
     */
    observe(caller: boolean, fragment: Fragment) {
        this.through = Math.max(this.through, fragment.end_ms);
        this.current?.reply?.observe(caller, fragment);
    }

    /** Match a commentary receipt to the active question.
     * @param event - ID of the local prompt accepted by the provider.
     */
    acknowledge(event: string) {
        this.current?.reply?.acknowledge(event);
    }

    /** Clear the previous question on a change of microphone or speaker state. */
    audioChanged() {
        this.current?.reply?.audio(this.listening());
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
        // A question is part of the running job. Queueing its answer behind
        // the job would deadlock. Never turn a late answer into fresh work.
        if (this.current) {
            this.append(
                "thinking",
                id,
                "Checking the reply against the pending request."
            );
            if (this.current.reply)
                void this.current.reply.respond(request, this.listening);
            return;
        }
        this.pending.push({ id, request, at: performance.now() });
        if (!this.running) void this.drain();
    }

    private changed() {
        for (const key of [
            ["conversation", this.chat],
            ["proposals", this.chat],
            ["conversations"],
        ])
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
                this.clear();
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

    private clear() {
        this.current?.stop.abort();
        this.current = undefined;
    }

    private async ask(id: string, requestId: string, card: CallPrompt | null) {
        const key = card ? card.id + ":" + card.inputHash : "chat";
        if (this.current?.key === key) return;
        this.clear();
        const stop = new AbortController();
        const signal = AbortSignal.any([stop.signal, this.signal]);
        this.current = { key, stop };
        this.changed();
        if (card) {
            const items = await api.mira.proposals.list.query(
                { id: this.chat },
                { signal }
            );
            if (signal.aborted) return;
            const proposal = items.length === 1 ? items[0] : undefined;
            if (
                proposal &&
                proposal.id === card.id &&
                proposal.inputHash === card.inputHash &&
                (proposal.tool === "mira_request_user_input"
                    ? checkProposalQuestionsInput(proposal.input) &&
                      proposal.input.questions.length === card.prompts.length
                    : proposal.decision && card.prompts.length === 1)
            ) {
                const reply = new CallReply(
                    { conversationId: this.chat, requestId },
                    signal,
                    proposal,
                    card,
                    (prompt) => this.append("commentary", id, prompt),
                    (status, view) => {
                        if (signal.aborted) return;
                        this.report(status, view);
                        if (!view) this.changed();
                    }
                );
                this.current.reply = reply;
                reply.start(this.through);
                return;
            }
        }
        this.report("Needs your input in chat");
        this.append(
            "commentary",
            id,
            "Ask the caller to review the pending request in chat. No voice answer is available."
        );
    }

    private async follow(id: string, requestId: string) {
        const { signal } = this;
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
                if (progress.waiting) {
                    await this.ask(id, requestId, progress.card);
                } else if (this.current) {
                    this.clear();
                    this.changed();
                    this.report("Checking…");
                    this.append(
                        "thinking",
                        id,
                        "The card has closed. Wait for the actual outcome."
                    );
                }
                if (
                    !progress.waiting &&
                    progress.state !== "queued" &&
                    progress.state !== "running"
                ) {
                    this.changed();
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
