import type { MiraMessage } from "@homelab/contracts/mira";
import type { MiraVoiceName } from "@homelab/contracts/miraVoice";
import { type IdentityClient, IdentityError } from "@homelab/ui/identity/client";
import * as v from "valibot";

import { api, requiresStepUp } from "../../api/client";
import { VoiceOutput } from "./call/voiceOutput";
import { chatMessageSource } from "./desktopClient";

const responseMetadata = v.object({ speechId: v.optional(v.string()) });
const turnDetection = v.object({
    create_response: v.boolean(),
    interrupt_response: v.boolean(),
});
const inputConfiguration = v.object({
    turn_detection: v.nullable(turnDetection),
    transcription: v.nullable(v.object({ model: v.string() })),
});
const sessionConfiguration = v.object({
    audio: v.object({ input: inputConfiguration }),
    tools: v.array(v.unknown()),
});
const eventSchema = v.object({
    type: v.string(),
    session: v.optional(sessionConfiguration),
    item_id: v.optional(v.string()),
    transcript: v.optional(v.string()),
    delta: v.optional(v.string()),
    response_id: v.optional(v.string()),
    response: v.optional(
        v.object({
            id: v.string(),
            status: v.optional(v.string()),
            metadata: v.optional(v.nullable(responseMetadata)),
        })
    ),
});
const outboxSchema = v.array(v.object({ id: v.string(), text: v.string() }));
type Utterance = { id: string; text: string | null; discarded: boolean };

type VoiceChoice = { model: string; voice: MiraVoiceName };

/** Browser-owned audio transport; ordinary Mira messages retain all task authority. */
export class MiraVoiceConnection {
    private conversationId: string;
    private readonly previewOnly: boolean;
    private changed: () => void;
    private listeners = new Set<() => void>();
    private value = {
        microphone: false,
        paused: false,
        speech: false,
        speaking: false,
        readingId: null as string | null,
        connection: "off",
        transcript: "",
        error: "",
        deliveryError: "",
        pending: 0,
        model: "gpt-realtime-2.1-mini",
        voice: "marin" as MiraVoiceName,
    };
    private pc: RTCPeerConnection | undefined;
    private channel: RTCDataChannel | undefined;
    private sender: RTCRtpSender | undefined;
    private stream: MediaStream | undefined;
    private audio = new Audio();
    private output: VoiceOutput | undefined;
    private generation = 0;
    private sessionReady = false;
    private captureGeneration = 0;
    private destroyed = false;
    private attempts = 0;
    private reconnectTimer: ReturnType<typeof setTimeout> | undefined;
    private renewalTimer: ReturnType<typeof setTimeout> | undefined;
    private connectionTimer: ReturnType<typeof setTimeout> | undefined;
    private sendTimer: ReturnType<typeof setTimeout> | undefined;
    private responseId: string | undefined;
    private responseDone = false;
    private playbackDone = false;
    private utterances = new Map<string, Utterance>();
    private spoken = new Set<string>();
    private initialized = false;
    private speechQueue: { id: string; text: string }[] = [];
    private outbox: { id: string; text: string }[] = [];
    private sending = false;
    private verification = new AbortController();
    private verificationPaused = false;
    private readonly identity: IdentityClient;

    /** Bind audio and retry identities to exactly one conversation.
     * @param conversationId - Owned conversation; switching conversations destroys this transport.
     * @param identity - The signed-in dashboard session used to verify message submission.
     * @param changed - Refresh visible text after ordinary message admission.
     * @param previewOnly - Keep settings previews separate from microphone capture and pending transcripts.
     */
    constructor(
        conversationId: string,
        identity: IdentityClient,
        changed: () => void,
        previewOnly = false
    ) {
        this.identity = identity;
        this.conversationId = conversationId;
        this.previewOnly = previewOnly;
        this.changed = changed;
        this.audio.autoplay = true;
        this.audio.muted = true;
        try {
            const model = localStorage.getItem(`mira.voice.model:${conversationId}`);
            if (model) this.value.model = model;
            if (previewOnly) return;
            this.outbox = v.parse(
                outboxSchema,
                JSON.parse(sessionStorage.getItem(this.outboxKey()) ?? "[]")
            );
            this.value.pending = this.outbox.length;
        } catch {
            /* Storage is optional; the live connection keeps its retry identities. */
        }
    }

    /** Subscribe React to audio state, without storing devices or credentials in React.
     * @param listener - Called after a state transition.
     * @returns Subscription cleanup.
     */
    subscribe = (listener: () => void) => {
        this.listeners.add(listener);
        return () => {
            this.listeners.delete(listener);
        };
    };
    /** Read the immutable current state.
     * @returns Microphone, playback and connection status.
     */
    snapshot = () => this.value;
    private update(change: Partial<typeof this.value>) {
        if (this.destroyed) return;
        this.value = { ...this.value, ...change };
        for (const listener of this.listeners) listener();
    }
    private outboxKey() {
        return `mira.voice.pending:${this.conversationId}`;
    }
    private persist() {
        if (this.previewOnly) return;
        try {
            sessionStorage.setItem(this.outboxKey(), JSON.stringify(this.outbox));
        } catch {
            /* Retry stays in memory. */
        }
        this.update({ pending: this.outbox.length });
    }
    private emit(event: object) {
        if (this.channel?.readyState === "open") this.channel.send(JSON.stringify(event));
    }

    /** Enable or release the microphone independently of spoken replies.
     * @param enabled - False stops every captured microphone track immediately.
     * @returns Completion of the browser permission/capture operation.
     */
    async microphone(enabled: boolean) {
        if (this.previewOnly) return;
        const capture = ++this.captureGeneration;
        this.update({ microphone: enabled, paused: false, error: "" });
        if (!enabled) {
            this.releaseMicrophone();
            this.discardInput();
            await this.sender?.replaceTrack(null).catch(() => {});
            this.reconcile();
            return;
        }
        try {
            const stream = await navigator.mediaDevices.getUserMedia({
                audio: {
                    echoCancellation: true,
                    noiseSuppression: true,
                    autoGainControl: true,
                    channelCount: 1,
                },
            });
            if (capture !== this.captureGeneration || this.destroyed) {
                for (const track of stream.getTracks()) track.stop();
                return;
            }
            this.releaseMicrophone();
            this.stream = stream;
            const track = stream.getAudioTracks()[0]!;
            track.enabled = false;
            track.addEventListener("ended", () => {
                if (this.stream === stream) void this.microphone(false);
            });
            // Negotiate the captured track, including its stream identity, in the offer.
            // A playback-only session may not have negotiated microphone transmission.
            this.closeConnection();
            this.reconcile();
        } catch {
            if (capture !== this.captureGeneration) return;
            this.releaseMicrophone();
            this.update({
                microphone: false,
                error: "Microphone access failed. Allow microphone access in your browser and try again.",
            });
            this.reconcile();
        }
    }

    /** Pause microphone transmission while keeping playback available.
     * @param paused - True disables the source track and removes it from the sender.
     * @returns Completion of media-sender detachment or reattachment.
     */
    async pause(paused: boolean) {
        if (!this.value.microphone) return;
        this.update({ paused, transcript: "" });
        for (const track of this.stream?.getAudioTracks() ?? []) track.enabled = false;
        await (paused
            ? this.sender?.replaceTrack(null).catch(() => {})
            : this.attachMicrophone());
        this.discardInput();
    }
    /** Toggle spoken replies without changing microphone capture.
     * @param enabled - Whether new Mira replies should be read aloud.
     */
    speech(enabled: boolean) {
        this.update({ speech: enabled, error: "" });
        if (!enabled) this.stopSpeaking();
        this.reconcile();
    }
    /** Prepare both preferences together, reconnecting only if the pair changed.
     * @param choice - Audio model and speaking voice for this transport.
     */
    selectVoice({ model, voice }: VoiceChoice) {
        if (this.value.model === model && this.value.voice === voice) return;
        this.update({ model, voice, error: "" });
        this.closeConnection();
        this.attempts = 0;
        this.reconcile();
    }
    /** Remember the Realtime speech model for this conversation in the current browser.
     * @param choice - Confirmed preferences. Auditioning a voice never saves them.
     */
    saveVoice(choice: VoiceChoice) {
        this.selectVoice(choice);
        try {
            localStorage.setItem(`mira.voice.model:${this.conversationId}`, choice.model);
        } catch {
            /* Optional preference storage. */
        }
    }
    /** Stop reading aloud; the Mira task and its queued messages continue. */
    stopSpeaking() {
        this.cancelSpeech();
        this.reconcile();
    }
    private cancelSpeech() {
        this.output?.reset();
        this.speechQueue = [];
        this.audio.muted = true;
        if (this.responseId && !this.responseDone)
            this.emit({ type: "response.cancel", response_id: this.responseId });
        this.emit({ type: "output_audio_buffer.clear" });
        this.responseId = undefined;
        this.speechRequestId = undefined;
        this.update({ speaking: false, readingId: null });
    }
    /** Observe durable replies once; history and reconnects never replay old speech.
     * @param messages - Latest page including streamed parts, or undefined while inactive.
     */
    messages(messages: readonly MiraMessage[] | undefined) {
        if (!messages || this.destroyed) return;
        for (const message of messages) {
            if (
                message.role !== "assistant" ||
                message.speechId ||
                message.state !== "completed" ||
                !message.content.trim() ||
                this.spoken.has(message.id)
            )
                continue;
            this.spoken.add(message.id);
            if (!this.initialized || !this.value.speech) continue;
            this.queueSpeech(message);
        }
        this.initialized = true;
        this.pumpSpeech();
        void this.sendPending();
    }
    /** Read one earlier reply without enabling automatic spoken replies.
     * @param message - Visible assistant message selected by the operator.
     */
    read(message: MiraMessage) {
        if (this.value.readingId === message.id) {
            this.stopSpeaking();
            return;
        }
        this.cancelSpeech();
        this.queueSpeech(message);
        if (this.speechQueue.length === 0) {
            this.reconcile();
            return;
        }
        this.update({ readingId: message.id, error: "" });
        this.reconcile();
        this.pumpSpeech();
    }
    private queueSpeech(message: MiraMessage) {
        const text = message.content
            .replaceAll(/```[\s\S]*?```/g, " Code is shown in the conversation. ")
            .replaceAll(/\[([^\]]+)\]\([^)]+\)/g, "$1");
        for (let start = 0; start < text.length;) {
            let end = Math.min(start + 1600, text.length);
            // Never split a UTF-16 surrogate pair between playback requests.
            if (end < text.length && text.codePointAt(end - 1)! > 0xff_ff) end--;
            this.speechQueue.push({ id: message.id, text: text.slice(start, end) });
            start = end;
        }
    }
    /** Retry an unavailable connection or an unacknowledged text submission. */
    retry() {
        this.verificationPaused = false;
        clearTimeout(this.sendTimer);
        this.sendTimer = undefined;
        void this.audio.play().catch(() => {});
        this.attempts = 0;
        this.update({ error: "", deliveryError: "" });
        this.reconcile();
        void this.sendPending();
    }
    /** Discard unsent transcripts; previously accepted task work is not cancelled. */
    discardPending() {
        this.verification.abort();
        this.verification = new AbortController();
        this.verificationPaused = false;
        this.outbox = [];
        clearTimeout(this.sendTimer);
        this.sendTimer = undefined;
        this.update({ transcript: "", deliveryError: "" });
        this.persist();
    }
    /** Attach lifecycle ownership, including React development remounts. */
    mount() {
        if (this.verification.signal.aborted) this.verification = new AbortController();
        this.destroyed = false;
        this.update({
            microphone: false,
            paused: false,
            speech: false,
            speaking: false,
            readingId: null,
            transcript: "",
            error: "",
            connection: "off",
        });
    }
    /** Release all media, timers and callbacks when leaving this conversation. */
    destroy() {
        this.verification.abort();
        this.destroyed = true;
        this.captureGeneration++;
        this.closeConnection();
        this.releaseMicrophone();
        clearTimeout(this.sendTimer);
        this.sendTimer = undefined;
    }
    private releaseMicrophone() {
        const stream = this.stream;
        this.stream = undefined;
        for (const track of stream?.getTracks() ?? []) track.stop();
    }
    private async attachMicrophone() {
        if (!this.sessionReady || !this.value.microphone || this.value.paused) return;
        const track = this.stream?.getAudioTracks()[0];
        const sender = this.sender;
        const generation = this.generation;
        if (!track || !sender) return;
        try {
            await sender.replaceTrack(track);
            if (
                generation === this.generation &&
                this.value.microphone &&
                !this.value.paused
            )
                track.enabled = true;
        } catch {
            if (generation !== this.generation) return;
            this.releaseMicrophone();
            this.update({
                microphone: false,
                transcript: "",
                error: "The microphone could not send audio. Turn it on again to reconnect.",
            });
            this.reconcile();
        }
    }
    private discardInput() {
        this.update({ transcript: "" });
        for (const item of this.utterances.values())
            if (item.text === null) item.discarded = true;
        this.emit({ type: "input_audio_buffer.clear" });
        this.flushTranscripts();
    }
    private reconcile() {
        if (this.destroyed) return;
        if (!this.value.speech && !this.value.readingId) {
            this.output?.close();
            this.output = undefined;
        } else if (!this.output && globalThis.AudioContext) {
            try {
                this.output = new VoiceOutput();
            } catch {
                // Keep the direct element on browsers without Web Audio.
            }
        }
        if (!this.value.microphone && !this.value.speech && !this.value.readingId) {
            this.closeConnection();
            this.update({ connection: "off" });
            return;
        }
        if (!this.pc) {
            clearTimeout(this.reconnectTimer);
            void this.connect();
        }
    }
    private closeConnection() {
        this.generation++;
        this.sessionReady = false;
        for (const track of this.stream?.getAudioTracks() ?? []) track.enabled = false;
        clearTimeout(this.reconnectTimer);
        clearTimeout(this.renewalTimer);
        clearTimeout(this.connectionTimer);
        this.cancelSpeech();
        this.output?.close();
        this.output = undefined;
        this.channel?.close();
        this.pc?.close();
        this.channel = undefined;
        this.pc = undefined;
        this.sender = undefined;
        this.audio.srcObject = null;
        this.utterances.clear();
        this.update({ transcript: "" });
    }
    private async connect() {
        const pc = new RTCPeerConnection();
        this.pc = pc;
        const generation = ++this.generation;
        const current = () => !this.destroyed && this.generation === generation;
        this.update({ connection: "connecting" });
        try {
            const track = this.stream?.getAudioTracks()[0];
            if (track) {
                track.enabled = false;
                this.sender = pc.addTrack(track, this.stream!);
            } else {
                this.sender = pc.addTransceiver("audio", {
                    direction: this.previewOnly ? "recvonly" : "sendrecv",
                }).sender;
            }
            pc.ontrack = (event) => {
                if (!current()) return;
                this.audio.srcObject = new MediaStream([event.track]);
                void this.audio.play().catch(() => {
                    if (current())
                        this.update({
                            error: "Your browser paused audio playback. Press Retry to allow spoken replies.",
                        });
                });
            };
            const channel = pc.createDataChannel("oai-events");
            this.channel = channel;
            channel.addEventListener("message", (event: MessageEvent<string>) => {
                if (!current()) return;
                try {
                    this.event(v.parse(eventSchema, JSON.parse(event.data)));
                } catch {
                    this.update({
                        error: "Voice received an unreadable event. Text chat is still available.",
                    });
                }
            });
            channel.addEventListener("open", () => {
                if (!current()) return;
                this.renewalTimer = setTimeout(() => {
                    if (current()) {
                        this.closeConnection();
                        this.reconcile();
                    }
                }, 55 * 60_000);
            });
            const disconnected = () => {
                if (current())
                    this.connectionFailed(
                        "Voice disconnected. Completed messages are saved. Please repeat any unfinished speech."
                    );
            };
            this.connectionTimer = setTimeout(disconnected, 60_000);
            channel.addEventListener("close", disconnected);
            pc.onconnectionstatechange = () => {
                if (["failed", "disconnected"].includes(pc.connectionState))
                    disconnected();
            };
            const offer = await pc.createOffer();
            if (!current()) return;
            await pc.setLocalDescription(offer);
            if (!current()) return;
            const offerInput = {
                model: this.value.model,
                voice: this.value.voice,
                sdp: offer.sdp!,
            };
            const answer = this.previewOnly
                ? await api.mira.voice.preview.mutate(offerInput)
                : await api.mira.voice.connect.mutate({
                      ...offerInput,
                      conversationId: this.conversationId,
                  });
            if (!current()) return;
            await pc.setRemoteDescription({ type: "answer", sdp: answer.sdp });
        } catch (error) {
            if (!current()) return;
            this.connectionFailed(
                error instanceof Error
                    ? error.message
                    : "Voice could not connect. Retry when the network is available."
            );
        }
    }
    private connectionFailed(error: string) {
        this.closeConnection();
        // A one-off preview or earlier reply is never replayed after a disconnect.
        if (!(this.value.microphone || this.value.speech) || ++this.attempts > 6) {
            this.update({ connection: "error", error });
            return;
        }
        this.update({ connection: "reconnecting", error });
        this.reconnectTimer = setTimeout(
            () => this.reconcile(),
            Math.min(15_000, 1000 * 2 ** (this.attempts - 1))
        );
    }
    private capturing() {
        const track = this.stream?.getAudioTracks()[0];
        return Boolean(
            this.sessionReady &&
            this.value.microphone &&
            !this.value.paused &&
            track?.enabled &&
            track.readyState === "live" &&
            this.sender?.track === track
        );
    }
    private event(event: v.InferOutput<typeof eventSchema>) {
        if (
            ["session.created", "session.updated"].includes(event.type) &&
            event.session
        ) {
            const input = event.session.audio.input;
            const inputReady = this.previewOnly
                ? input.turn_detection === null && input.transcription === null
                : input.turn_detection?.create_response === false &&
                  input.turn_detection.interrupt_response === false &&
                  input.transcription?.model === "gpt-transcribe";
            if (!inputReady || event.session.tools.length > 0) {
                // Unified SDP setup can announce defaults before applying the server configuration.
                if (event.type === "session.created") return;
                this.closeConnection();
                this.update({
                    connection: "error",
                    error: "Voice configuration was not accepted. Choose another voice model or retry.",
                });
                return;
            }
            clearTimeout(this.connectionTimer);
            this.sessionReady = true;
            this.attempts = 0;
            this.update({ connection: "connected", error: "" });
            void this.attachMicrophone();
            this.pumpSpeech();
        }
        if (
            [
                "input_audio_buffer.speech_started",
                "input_audio_buffer.committed",
            ].includes(event.type) &&
            event.item_id &&
            !this.utterances.has(event.item_id)
        ) {
            this.utterances.set(event.item_id, {
                id: crypto.randomUUID(),
                text: null,
                discarded: !this.capturing(),
            });
            if (this.capturing()) {
                this.stopSpeaking();
                this.update({ transcript: "Listening…" });
            }
        }
        if (
            event.type === "conversation.item.input_audio_transcription.delta" &&
            event.item_id
        ) {
            const item = this.utterances.get(event.item_id);
            if (item && !item.discarded && this.capturing())
                this.update({
                    transcript:
                        (this.value.transcript === "Listening…"
                            ? ""
                            : this.value.transcript) + (event.delta ?? ""),
                });
        }
        if (
            [
                "conversation.item.input_audio_transcription.completed",
                "conversation.item.input_audio_transcription.failed",
            ].includes(event.type) &&
            event.item_id
        ) {
            const item = this.utterances.get(event.item_id);
            if (item && item.text === null) item.text = event.transcript?.trim() ?? "";
            this.emit({ type: "conversation.item.delete", item_id: event.item_id });
            if (event.type.endsWith("failed") && item && !item.discarded)
                this.update({
                    transcript: "",
                    error: "Speech could not be transcribed. Please repeat it or type your message.",
                });
            this.flushTranscripts();
        }
        if (event.type === "response.created" && event.response) {
            if (
                !this.speechRequestId ||
                event.response.metadata?.speechId !== this.speechRequestId
            ) {
                this.emit({ type: "response.cancel", response_id: event.response.id });
                return;
            }
            this.responseId = event.response.id;
            this.output?.accept();
        }
        if (
            event.type === "output_audio_buffer.started" &&
            this.responseId &&
            event.response_id === this.responseId &&
            (this.value.speech || this.value.readingId)
        ) {
            if (this.output) this.output.play(this.audio);
            else this.audio.muted = false;
        }
        if (
            event.type === "output_audio_buffer.stopped" &&
            this.responseId &&
            event.response_id === this.responseId
        ) {
            this.playbackDone = true;
            this.finishSpeech();
        }
        if (
            event.type === "response.done" &&
            event.response &&
            event.response.id === this.responseId
        ) {
            this.responseDone = true;
            if (event.response.status !== "completed") {
                this.audio.muted = true;
                this.output?.reset();
                this.playbackDone = true;
                if (event.response.status !== "cancelled")
                    this.update({
                        error: "OpenAI could not read this reply. The full text remains in the conversation.",
                    });
            }
            this.finishSpeech();
        }
        if (event.type === "error") {
            this.stopSpeaking();
            this.update({
                error: "OpenAI voice reported an error. Text chat is still available; retry voice if needed.",
            });
        }
    }
    private flushTranscripts() {
        for (const [key, item] of this.utterances) {
            if (item.text === null && !item.discarded) break;
            this.utterances.delete(key);
            if (!item.discarded && item.text && /[\p{L}\p{N}]/u.test(item.text)) {
                this.outbox.push({ id: item.id, text: item.text });
                this.update({ transcript: item.text });
            } else if (!item.discarded && this.utterances.size === 0)
                this.update({ transcript: "" });
        }
        this.persist();
        void this.sendPending();
    }
    private async sendPending() {
        if (
            this.sending ||
            this.destroyed ||
            this.verificationPaused ||
            this.sendTimer !== undefined ||
            this.previewOnly
        )
            return;
        const next = this.outbox[0];
        if (!next) return;
        this.sending = true;
        const lifetime = this.verification.signal;
        try {
            const source = await chatMessageSource();
            if (!this.destroyed && this.outbox[0]?.id === next.id) {
                await this.identity.verifiedOperation(
                    (signal) =>
                        api.mira.conversations.send.mutate(
                            {
                                ...source,
                                conversationId: this.conversationId,
                                requestId: next.id,
                                text: next.text,
                                attachmentIds: [],
                            },
                            { signal: AbortSignal.any([signal, lifetime]) }
                        ),
                    requiresStepUp,
                    lifetime
                );
                this.update({ deliveryError: "" });
                this.outbox = this.outbox.filter((item) => item.id !== next.id);
                this.persist();
                if (this.value.transcript === next.text) this.update({ transcript: "" });
                this.changed();
            }
        } catch (error) {
            if (lifetime.aborted) return;
            if (
                (error instanceof IdentityError && error.code === "CANCELLED") ||
                requiresStepUp(error)
            ) {
                this.verificationPaused = true;
                this.update({
                    deliveryError:
                        "Verify your identity to send the waiting voice transcript. Choose Retry when ready.",
                });
                return;
            }
            this.update({
                deliveryError: "Could not send. Retrying automatically.",
            });
            this.sendTimer = setTimeout(() => {
                this.sendTimer = undefined;
                void this.sendPending();
            }, 5000);
            return;
        } finally {
            this.sending = false;
        }
        void this.sendPending();
    }
    private speechRequestId: string | undefined;
    private pumpSpeech() {
        if (
            (!this.value.speech && !this.value.readingId) ||
            this.value.speaking ||
            this.channel?.readyState !== "open" ||
            !this.sessionReady
        )
            return;
        const next = this.speechQueue.shift();
        if (!next) return;
        this.audio.muted = true;
        if (this.audio.srcObject && this.audio.srcObject instanceof MediaStream)
            this.output?.prepareSpeaker(this.audio, this.audio.srcObject);
        this.speechRequestId = crypto.randomUUID();
        this.responseDone = false;
        this.playbackDone = false;
        this.update({ speaking: true, readingId: next.id });
        this.emit({
            type: "response.create",
            response: {
                conversation: "none",
                output_modalities: ["audio"],
                metadata: { speechId: this.speechRequestId },
                input: [
                    {
                        type: "message",
                        role: "user",
                        content: [{ type: "input_text", text: next.text }],
                    },
                ],
            },
        });
    }
    private finishSpeech() {
        if (!this.responseDone || !this.playbackDone) return;
        if (this.output) this.output.drain(() => this.advanceSpeech());
        else this.advanceSpeech();
    }
    private advanceSpeech() {
        this.audio.muted = true;
        this.responseId = undefined;
        this.speechRequestId = undefined;
        this.update({ speaking: false, readingId: this.speechQueue[0]?.id ?? null });
        if (this.speechQueue.length === 0) {
            this.reconcile();
        }
        this.pumpSpeech();
    }
}
