import { checkProposalQuestionsInput } from "@homelab/contracts/generated/httpValidators";
import type { MiraProposal } from "@homelab/contracts/mira";

import { api, requiresStepUp } from "../../../api/client";
import { agreement, asksToProceed } from "./callDecision";
import type { CallerTurn, Fragment } from "./callTranscript";

type Progress = Awaited<ReturnType<typeof api.mira.voice.progress.query>>;
export type CallPrompt = NonNullable<Progress["card"]>;
type Request = { conversationId: string; requestId: string };
type Prompt = {
    readonly first: number;
    readonly event: string;
    confirmed: boolean;
    speech: string;
    end: number;
    askedAt: number;
};

export interface CallCardState {
    readonly proposal: MiraProposal;
    readonly answers: ReadonlyMap<string, string>;
    readonly call: { request: Request; lines: Record<string, string> };
    readonly openReview: boolean;
    readonly dismissReview: () => void;
    readonly manual: () => boolean;
    readonly visible: (visible: boolean) => void;
}

/** A single receipt can collect one or more answers. Its lifetime is bounded by
 * the current job, its existing expiry, and the original call's abort signal. */
export class CallReply {
    private readonly answers = new Map<string, string>();
    private readonly lines = new Map<string, string>();
    private readonly keys: string[];
    private prompt: Prompt | undefined;
    private paused = false;
    private dismissed = false;
    private onScreen = false;
    private first = 0;
    private lastInput = 0;
    private retry: ReturnType<typeof setTimeout> | undefined;
    private reminder: ReturnType<typeof setTimeout> | undefined;
    private sending = false;
    private readonly request: Request;
    private readonly signal: AbortSignal;
    private readonly proposal: MiraProposal;
    private readonly card: CallPrompt;
    private readonly say: (message: string) => string | undefined;
    private readonly report: (status: string, card?: CallCardState) => void;

    /** Bind the exact card shown locally to its short, server-checked spoken prompts.
     * @param request - The original caller request, never a model-selected reference.
     * @param signal - Stops all activity on replacement, cancellation or hang-up.
     * @param proposal - Complete local review, kept out of the Live session.
     * @param card - Speakable parts and immutable receipt identity.
     * @param say - Append a prompt to the original delegation and return its event ID.
     * @param report - Present the same pending question and tap actions.
     */
    constructor(
        request: Request,
        signal: AbortSignal,
        proposal: MiraProposal,
        card: CallPrompt,
        say: (message: string) => string | undefined,
        report: (status: string, card?: CallCardState) => void
    ) {
        this.request = request;
        this.signal = signal;
        this.proposal = proposal;
        this.card = card;
        this.say = say;
        this.report = report;
        this.keys =
            proposal.tool === "mira_request_user_input" &&
            checkProposalQuestionsInput(proposal.input)
                ? proposal.input.questions.map((q) => q.id)
                : [];
    }

    /** Start after the call's last observed fragment.
     * @param offset - High-water mark before the question was available.
     * @param choice - Already spoken answer to this exact format choice, never an approval.
     */
    start(offset: number, choice?: CallerTurn) {
        this.first = offset;
        this.signal.addEventListener("abort", () => this.clearTimers(), { once: true });
        if (choice && this.keys.length === 1 && !this.card.showDetails) {
            void this.submit(choice, this.keys[0]);
            return;
        }
        this.ask();
        if (this.card.showDetails) {
            const reminder = setTimeout(() => {
                if (
                    !this.signal.aborted &&
                    !this.paused &&
                    !this.sending &&
                    !this.onScreen
                )
                    this.say(
                        "The action cannot proceed. Ask the caller to open Review to see the exact details before deciding."
                    );
            }, 800);
            this.signal.addEventListener("abort", () => clearTimeout(reminder), {
                once: true,
            });
        }
    }

    private clearTimers() {
        clearTimeout(this.retry);
        clearTimeout(this.reminder);
    }

    private show(status: string) {
        this.report(status, {
            proposal: this.proposal,
            answers: new Map(this.answers),
            call: { request: this.request, lines: Object.fromEntries(this.lines) },
            openReview: this.card.showDetails && !this.dismissed,
            dismissReview: this.dismissReview,
            manual: this.manual,
            visible: this.visible,
        });
    }

    private readonly dismissReview = () => {
        if (this.signal.aborted || !this.card.showDetails || this.dismissed) return;
        this.dismissed = true;
        this.show(this.paused ? "" : "Review the request");
    };

    private readonly manual = () => {
        if (this.signal.aborted || this.sending) return false;
        if (this.paused) return true;
        this.paused = true;
        this.clearTimers();
        this.prompt = undefined;
        this.show("");
        return true;
    };

    private readonly visible = (visible: boolean) => {
        if (this.onScreen === visible || this.signal.aborted) return;
        this.onScreen = visible;
        if (!this.card.showDetails || this.paused || this.sending) return;
        if (visible) this.ask();
        else {
            this.clearTimers();
            this.prompt = undefined;
        }
    };

    private ask(repeat = false) {
        this.clearTimers();
        this.prompt = undefined;
        if (this.signal.aborted || this.paused) return;
        if (this.card.showDetails && !this.onScreen) {
            this.show("Review the request");
            if (repeat)
                this.say("Ask the caller to open Review and check the change first.");
            return;
        }
        const approval = this.keys.length === 0;
        this.show(approval ? "Waiting for approval" : "Waiting for your answer");
        const event = this.say(
            (repeat ? "No reply confirmed. " : "") +
                (approval
                    ? "This needs permission. Ask now."
                    : "This step needs an answer. Ask now.") +
                " Wait for the caller. Delegate their reply. Data:\n" +
                this.card.prompts[this.answers.size]
        );
        if (event) {
            this.prompt = {
                event,
                first: this.first,
                confirmed: false,
                speech: "",
                end: 0,
                askedAt: 0,
            };
            // An append acknowledgement confirms delivery, not that the
            // question was spoken. Allow one retry and then point to Chat.
            this.retry = setTimeout(() => {
                if (
                    this.signal.aborted ||
                    this.paused ||
                    this.sending ||
                    this.prompt?.event !== event ||
                    this.prompt.askedAt
                )
                    return;
                if (repeat) this.useCard();
                else this.ask(true);
            }, 15_000);
        }
    }

    private useCard() {
        this.manual();
        this.show("Answer in chat");
        this.say(
            "This step is still waiting. No answer was recorded. Ask the caller to use the card in chat."
        );
    }

    /** Invalidate an unfinished answer when the microphone or playback changes.
     * @param available - Whether a new spoken question can be heard and answered.
     */
    audio(available: boolean) {
        this.clearTimers();
        this.prompt = undefined;
        if (
            available &&
            !this.paused &&
            !this.sending &&
            (!this.card.showDetails || this.onScreen)
        )
            this.ask();
    }

    /** Require the provider to accept this exact prompt before tracking speech.
     * @param event - Acknowledged local event ID, not a delegation ID.
     */
    acknowledge(event: string) {
        if (this.prompt?.event === event) this.prompt.confirmed = true;
    }

    /** Track the question separately from the caller's answer.
     * @param caller - Only microphone captions can supply an answer.
     * @param part - Timestamped part of one utterance.
     */
    observe(caller: boolean, part: Fragment) {
        this.first = Math.max(this.first, part.end_ms);
        if (caller) {
            this.lastInput = Math.max(this.lastInput, part.end_ms);
            const prompt = this.prompt;
            if (prompt?.askedAt && part.start_ms >= prompt.end && part.delta.trim()) {
                clearTimeout(this.reminder);
                // The voice model can answer conversationally without issuing
                // a delegation. Silence is never authority to use a caption.
                this.reminder = setTimeout(() => {
                    if (
                        !this.signal.aborted &&
                        !this.paused &&
                        !this.sending &&
                        (!this.prompt || this.prompt === prompt)
                    )
                        this.ask(true);
                }, 7500);
            }
            return;
        }
        const prompt = this.prompt;
        if (
            !prompt?.confirmed ||
            part.start_ms < prompt.first ||
            part.end_ms < prompt.end
        )
            return;
        if (prompt.askedAt && part.delta.trim()) {
            if (
                this.lastInput > prompt.end &&
                part.start_ms >= this.lastInput &&
                !part.delta.includes("?")
            )
                return;
            // Later speech cannot implicitly re-arm a previous question.
            this.prompt = undefined;
            return;
        }
        prompt.end = part.end_ms;
        if (prompt.speech.length + part.delta.length > 1600) {
            this.prompt = undefined;
            return;
        }
        prompt.speech += part.delta;
        if (
            /\?\s*$/u.test(prompt.speech) &&
            (this.keys.length > 0 || asksToProceed(prompt.speech, this.proposal))
        )
            prompt.askedAt = performance.now();
    }

    /** Consume one turn only if it answered the same audible question.
     * @param capture - Sealed microphone turn with the original transcript ID.
     * @param listening - Check live audio, mute and visibility again at submission.
     */
    async respond(capture: Promise<CallerTurn | undefined>, listening: () => boolean) {
        const pending = this.prompt;
        if (this.paused || !listening()) {
            this.say("This step still needs an answer with the card in chat.");
            return;
        }
        if (this.sending) return;
        this.clearTimers();
        const turn = await capture;
        if (this.paused || this.sending || this.signal.aborted) return;
        if (pending !== this.prompt) {
            if (!this.prompt && listening()) this.ask(true);
            return;
        }
        if (
            !pending ||
            !turn ||
            !pending.askedAt ||
            !listening() ||
            performance.now() - pending.askedAt > 30_000 ||
            turn.start < pending.end ||
            turn.end > pending.end + 30_000 ||
            this.lastInput > turn.end ||
            (this.card.showDetails &&
                (!this.onScreen || document.visibilityState !== "visible")) ||
            turn.text.includes("?") ||
            turn.text.length > 4000
        ) {
            if (listening()) this.ask(true);
            return;
        }
        const question = this.keys[this.answers.size];
        const approve = agreement(turn.text);
        if (!question && approve === undefined) {
            this.ask(true);
            return;
        }
        await this.submit(turn, question, approve);
    }

    private async submit(turn: CallerTurn, question?: string, approve?: boolean) {
        if (this.signal.aborted || (!question && approve === undefined)) return;
        const { id, inputHash } = this.card;
        const options = { signal: this.signal };
        this.prompt = undefined;
        this.sending = true;
        try {
            if (question) {
                this.answers.set(question, turn.text);
                this.lines.set(question, turn.id);
                if (this.answers.size < this.keys.length) {
                    this.sending = false;
                    this.ask();
                    return;
                }
                await api.mira.proposals.answer.mutate(
                    {
                        id,
                        inputHash,
                        answers: Object.fromEntries(this.answers),
                        call: {
                            request: this.request,
                            lines: Object.fromEntries(this.lines),
                        },
                    },
                    options
                );
            } else {
                await api.mira.proposals.decide.mutate(
                    { id, inputHash, approve: approve!, call: this.request },
                    options
                );
            }
            if (!this.signal.aborted) this.report("Checking…");
        } catch (error) {
            if (this.signal.aborted) return;
            this.sending = false;
            this.paused = true;
            const message = requiresStepUp(error)
                ? "Verify your identity in chat"
                : "Check the request in chat";
            if (question) {
                this.answers.delete(question);
                this.lines.delete(question);
            }
            this.show(message);
            this.say(message + ". No answer confirmed. Do not retry.");
        }
    }
}
