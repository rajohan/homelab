import { checkProposalQuestionsInput } from "@homelab/contracts/generated/httpValidators";
import type { QueryClient } from "@tanstack/react-query";

import { api, dashboardErrorStatus, requiresStepUp } from "../../../api/client";
import { chatMessageSource } from "../desktopClient";
import { sameChoice } from "./callChoice";
import { CallProgress } from "./callProgress";
import { type CallCardState, type CallPrompt, CallReply } from "./callReply";
import type { CallerTurn, Fragment } from "./callTranscript";

const captionGrace = 850;
const requestLimit = 12_000;

type SpokenRequest = {
    offset: number;
    extended: number;
    started: number;
    captionsUntil: number;
    stop: AbortController;
};

type Update = "thinking" | "commentary" | "instructions";
type Append = (
    type: Update,
    id: string,
    content: string,
    reply?: string
) => string | undefined;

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

/** The call only sends caller words through ordinary chat admission. The application
 * owns the mapping from each Live delegation to one immutable chat request. */
export class CallWork {
    private readonly chat: string;
    private readonly queries: QueryClient;
    private readonly signal: AbortSignal;
    private readonly append: Append;
    private readonly report: (status: string, card?: CallCardState) => void;
    private readonly listening: () => boolean;
    private readonly speaking: () => boolean;
    private current?:
        | { key: string; stop: AbortController; reply?: CallReply }
        | undefined;
    private through = 0;
    private latestCaller = 0;
    private capturedThrough = 0;
    private collecting: SpokenRequest | undefined;
    private captionOrder = Promise.resolve(0);
    private firstCard: CallerTurn | undefined;
    private readonly capture: (offset: number) => Promise<CallerTurn | undefined>;
    private readonly seen = new Set<string>();
    private readonly pending: {
        id: string;
        request: Promise<CallerTurn | undefined>;
        at: number;
        parent?: CallerTurn | undefined;
        turn?: CallerTurn | undefined;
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
     * @param speaking - Check for continuing caller audio before sealing the first request.
     */
    constructor(
        chat: string,
        queries: QueryClient,
        signal: AbortSignal,
        capture: (offset: number) => Promise<CallerTurn | undefined>,
        append: Append,
        report: (status: string, card?: CallCardState) => void,
        listening: () => boolean,
        speaking: () => boolean = () => false
    ) {
        this.chat = chat;
        this.queries = queries;
        this.signal = signal;
        this.capture = capture;
        this.append = append;
        this.report = report;
        this.listening = listening;
        this.speaking = speaking;
    }

    /** Record transcript timing without giving the voice model a decision endpoint.
     * @param caller - True for input from the microphone.
     * @param fragment - Timestamped speech on the call's own timeline.
     */
    observe(caller: boolean, fragment: Fragment) {
        this.through = Math.max(this.through, fragment.end_ms);
        const turn = this.collecting;
        if (turn && /[\p{L}\p{N}]/u.test(fragment.delta)) {
            if (!caller || fragment.start_ms - this.latestCaller > 2400)
                this.endCollection();
            else if (fragment.end_ms > turn.offset) turn.extended = performance.now();
        }
        if (caller && fragment.delta.trim())
            this.latestCaller = Math.max(this.latestCaller, fragment.end_ms);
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
        this.firstCard = undefined;
        this.endCollection();
        for (const pending of this.pending) pending.parent = undefined;
        this.current?.reply?.audio(this.listening());
    }

    private endCollection() {
        this.collecting?.stop.abort();
        this.collecting = undefined;
    }

    // One uninterrupted request can produce several delegation events. Give
    // the caller time to finish the next clause before sealing the first one.
    // Only a new delegation can advance the boundary of a chat submission.
    private async captionBoundary(offset: number) {
        const turn = {
            offset,
            extended: 0,
            started: performance.now(),
            captionsUntil: 0,
            stop: new AbortController(),
        };
        if (!this.running && !this.current) this.collecting = turn;
        await delay(captionGrace, this.signal);
        if (this.collecting === turn && this.listening() && this.speaking())
            turn.extended = performance.now();
        const listening = AbortSignal.any([turn.stop.signal, this.signal]);
        while (!this.signal.aborted) {
            const speechUntil =
                this.collecting === turn && turn.extended ? turn.extended + 2400 : 0;
            const deadline = Math.min(
                turn.started + requestLimit,
                Math.max(turn.captionsUntil, speechUntil)
            );
            const remaining = deadline - performance.now();
            if (remaining <= 0) break;
            // Wake on an interruption, but keep any grace for a merged clause.
            await delay(remaining, this.collecting === turn ? listening : this.signal);
        }
        if (this.collecting === turn) this.endCollection();
        return turn.offset;
    }

    private async spokenRequest(offset: number) {
        // Start both timers immediately. Order only the transcript boundaries:
        // collecting a later offset first would also consume the earlier words.
        const boundary = this.captionBoundary(offset);
        this.captionOrder = this.captionOrder.then(() => boundary);
        const end = await this.captionOrder;
        if (this.signal.aborted) return;
        const line = await this.capture(end);
        if (line) this.capturedThrough = Math.max(this.capturedThrough, line.end);
        return line;
    }

    /** Accept an ordered provider event once. Give late transcript deltas time to arrive.
     * @param id - Opaque client delegation identifier.
     * @param offset - Position on the call's timeline, in milliseconds.
     */
    delegate(id: string, offset: number) {
        if (this.signal.aborted || this.seen.has(id)) return;
        this.seen.add(id);
        const turn = this.collecting;
        if (
            turn &&
            !this.current &&
            offset >= turn.offset &&
            offset - this.latestCaller <= 2400 &&
            performance.now() - turn.started < requestLimit
        ) {
            // A new boundary needs its own caption grace, even when the
            // preceding clause has already used most of its wait.
            if (offset > turn.offset)
                turn.captionsUntil = performance.now() + captionGrace;
            turn.offset = offset;
            this.append(
                "thinking",
                id,
                "Still listening to the same request. Wait for the chat's response."
            );
            return;
        }
        this.endCollection();
        // Suppress an automatic "I'll check" while we are still matching
        // microphone captions to a card or waiting for chat admission.
        let status =
            "Checking the caller's words. No work has started yet. Wait for a chat card before asking any question, even about format.";
        if (this.current)
            status =
                "A response is still needed. No answer has been confirmed. Wait for the card result.";
        else if (this.running)
            status =
                "Wait for the chat to identify a new request. Do not announce or repeat previous work.";
        this.append("thinking", id, status);
        if (!this.current && this.pending.length >= 4) {
            this.append(
                "commentary",
                id,
                "No request started. Finish the pending work first."
            );
            return;
        }
        const request = this.spokenRequest(offset);
        // A question is part of the running job. Queueing its answer behind
        // the job would deadlock. Never turn a late answer into fresh work.
        if (this.current) {
            if (this.current.reply)
                void this.current.reply.respond(request, this.listening);
            else
                this.append(
                    "commentary",
                    id,
                    "The pending step cannot continue. Ask the caller to answer the card in chat."
                );
            return;
        }
        const item: (typeof this.pending)[number] = {
            id,
            request,
            at: performance.now(),
            parent: this.listening() ? this.firstCard : undefined,
        };
        this.pending.push(item);
        void request.then(
            (turn) => {
                item.turn = turn;
                return turn;
            },
            () => {}
        );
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
            const line = await request;
            if (signal.aborted) return;
            // Live can delegate the same short answer again after the card
            // closed. With no new words there is nothing to repeat or submit.
            if (
                !line &&
                this.capturedThrough &&
                this.latestCaller <= this.capturedThrough
            )
                continue;
            this.report("Checking…");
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
                    "The chat accepted this request. It owns all follow-up questions. Wait for status and ask only after a card arrives."
                );
                this.firstCard = line;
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
            } finally {
                this.firstCard = undefined;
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
        const original = this.firstCard;
        this.firstCard = undefined;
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
                // Live can ask a format question while the worker is still
                // creating its first card. Consume that exact delegated turn
                // once instead of queueing it as a second chat task.
                const next = this.pending[0];
                if (
                    original &&
                    original.id === requestId &&
                    next?.parent === original &&
                    this.pending.length === 1 &&
                    next.turn &&
                    !card.showDetails &&
                    next.turn.end >= this.latestCaller &&
                    this.listening() &&
                    performance.now() - next.at <= 30_000 &&
                    sameChoice(proposal, original, next.turn)
                ) {
                    this.pending.shift();
                    reply.start(this.through, next.turn);
                } else {
                    reply.start(this.through);
                }
                return;
            }
        }
        this.report("Needs your input in chat");
        this.append(
            "commentary",
            id,
            "This step is blocked. Ask the caller now to answer the pending card in chat. No voice answer is available."
        );
    }

    private async follow(id: string, requestId: string) {
        const { signal } = this;
        const feed = new CallProgress((kind, text, reply) =>
            this.append(kind, id, text, reply)
        );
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
                feed.update(progress);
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
                    this.report(feed.finish(progress) ? "" : "Check the result in chat");
                    return;
                }
            }
            await delay(i < 6 ? 900 : 2500, signal);
        }
    }
}
