import type { IdentityClient } from "@homelab/ui/identity/client";
import type { QueryClient } from "@tanstack/react-query";
import * as v from "valibot";

import { api, requiresStepUp } from "../../../api/client";
import { DashboardError } from "../../../api/mcp";
import {
    browserOffer,
    CallMeter,
    CallVideo,
    release,
    type Sharing,
    videoSlot,
    type VideoSource,
} from "./callMedia";
import { CallNotes } from "./callNotes";
import type { CallCardState } from "./callReply";
import { watchCallSession } from "./callSession";
import { CallTranscript } from "./callTranscript";
import { CallWork } from "./callWork";

const caption = v.object({
    delta: v.pipe(v.string(), v.maxLength(8192)),
    client_event_id: v.nullish(v.string()),
    start_ms: v.pipe(v.number(), v.minValue(0)),
    end_ms: v.pipe(v.number(), v.minValue(0)),
});
const delegation = v.object({
    offset_ms: v.pipe(v.number(), v.minValue(0)),
    delegation: v.object({
        id: v.pipe(v.string(), v.minLength(1), v.maxLength(256)),
        target: v.literal("client"),
    }),
});

type Phase = "ready" | "connecting" | "live" | "ending" | "ended";
const initial = {
    phase: "ready" as Phase,
    startedAt: 0,
    seconds: 0,
    muted: false,
    audioBlocked: false,
    videoAvailable: false,
    sharing: undefined as Sharing | undefined,
    capturing: undefined as VideoSource | undefined,
    work: "",
    card: undefined as CallCardState | undefined,
    error: "",
    noteFailed: false,
};
export type CallState = typeof initial;

/** One call belongs to the original chat, independent of which page or panel shows it. */
export class LiveCall {
    readonly id: string;
    readonly title: string;
    private readonly identity: IdentityClient;
    private readonly queries: QueryClient;
    private readonly lifetime = new AbortController();
    private readonly media = new AbortController();
    private readonly listeners = new Set<() => void>();
    private readonly words = new CallTranscript();
    private readonly work: CallWork;
    private readonly chatAndTools: boolean;
    private readonly audio = new Audio();
    private state = initial;
    private peer: RTCPeerConnection | undefined;
    private channel: RTCDataChannel | undefined;
    private mic: MediaStream | undefined;
    private meter: CallMeter | undefined;
    private video: CallVideo | undefined;
    private slot: RTCRtpTransceiver | undefined;
    private timeout: ReturnType<typeof setTimeout> | undefined;
    private lost: ReturnType<typeof setTimeout> | undefined;
    private clock: ReturnType<typeof setInterval> | undefined;
    private notes: CallNotes | undefined;
    private finishing = false;
    private usage = 0;

    /** Create an inactive call without opening devices or contacting the provider.
     * @param chat - Owned chat selected when the operator pressed Call.
     * @param identity - Sign-in and fresh verification for this operator.
     * @param queries - Cache shared by the full and compact conversations.
     * @param chatAndTools - A direct press granting this call access to the selected chat.
     */
    constructor(
        chat: { id: string; title: string },
        identity: IdentityClient,
        queries: QueryClient,
        chatAndTools: boolean
    ) {
        this.id = chat.id;
        this.chatAndTools = chatAndTools;
        this.title = chat.title;
        this.identity = identity;
        this.queries = queries;
        this.work = new CallWork(
            chat.id,
            queries,
            this.media.signal,
            async (offset) => {
                const request = this.words.collect(this.notes?.append, offset);
                this.notify();
                await this.saveMessages();
                return request;
            },
            (kind, id, text, reply) => this.append(kind, id, text, reply),
            (status, card) => this.update({ work: status, card }),
            () =>
                this.state.phase === "live" &&
                !this.state.muted &&
                !this.state.audioBlocked &&
                !this.media.signal.aborted,
            () => this.meter?.speaking() ?? false
        );
    }

    /** Subscribe a control surface to this call.
     * @param listener - Called after an immutable state change.
     * @returns A cleanup callback that does not hang up the call.
     */
    subscribe = (listener: () => void) => {
        this.listeners.add(listener);
        return () => {
            this.listeners.delete(listener);
        };
    };
    /** Read the current call state.
     * @returns A stable snapshot until the next event.
     */
    snapshot = () => this.state;
    /** Read the last provisional messages for the open chat.
     * @returns Stable message bubbles until the next transcript update.
     */
    spoken = this.words.snapshot;
    /** Sample the local-only waveform.
     * @returns Current level or silence when metering is unavailable.
     */
    level = () => this.meter?.level() ?? 0;

    private notify() {
        for (const listener of this.listeners) listener();
    }

    private update(change: Partial<CallState>) {
        if (this.lifetime.signal.aborted) return;
        this.state = { ...this.state, ...change };
        this.notify();
    }

    /** Open the microphone and a single WebRTC session after a deliberate call gesture.
     * @returns Completion of offer negotiation. Audio starts at session.started.
     */
    async start() {
        if (this.state.phase !== "ready" || this.lifetime.signal.aborted) return;
        if (!this.chatAndTools) {
            await this.finish("Press the phone button in chat to start a call.");
            return;
        }
        const signal = this.media.signal;
        this.update({ phase: "connecting" });
        watchCallSession(this.queries, signal, () => {
            this.update({
                phase: "ended",
                card: undefined,
                sharing: undefined,
                capturing: undefined,
                noteFailed: false,
                error: "Call ended. Check your sign-in and try again.",
            });
            this.dispose();
        });
        if (signal.aborted) return;
        this.timeout = setTimeout(
            () => void this.finish("Call timed out. Try again."),
            90_000
        );
        try {
            try {
                this.meter = new CallMeter();
            } catch {
                // Voice remains usable without Web Audio.
            }
            const mic = await navigator.mediaDevices.getUserMedia({
                audio: {
                    echoCancellation: true,
                    noiseSuppression: true,
                    autoGainControl: true,
                    channelCount: 1,
                },
                video: false,
            });
            if (signal.aborted) return release(mic);
            this.mic = mic;
            const track = mic.getAudioTracks()[0];
            if (!track || track.readyState !== "live")
                throw new Error("No live microphone track.");
            track.enabled = false;
            track.addEventListener(
                "ended",
                () => void this.finish("The microphone disconnected."),
                { signal }
            );
            const peer = new RTCPeerConnection();
            this.peer = peer;
            peer.addTrack(track, mic);
            this.slot = videoSlot(peer);
            this.meter?.listen(mic);
            this.meter?.warmOutput();
            peer.ontrack = ({ track: output }) => {
                if (output.kind !== "audio" || signal.aborted) return;
                const stream = new MediaStream([output]);
                this.audio.srcObject = stream;
                this.meter?.speaker(this.audio, stream);
                void this.play();
            };
            peer.onconnectionstatechange = () => {
                if (signal.aborted) return;
                clearTimeout(this.lost);
                if (peer.connectionState === "disconnected")
                    this.lost = setTimeout(
                        () => void this.finish("Call disconnected."),
                        8000
                    );
                else if (["failed", "closed"].includes(peer.connectionState))
                    void this.finish("Call disconnected.");
            };
            const channel = peer.createDataChannel("oai-events");
            this.channel = channel;
            const events = { signal: this.lifetime.signal };
            channel.addEventListener(
                "message",
                (event: MessageEvent<unknown>) => this.receive(event.data),
                events
            );
            channel.addEventListener(
                "close",
                () => void this.finish("Call disconnected."),
                events
            );
            channel.addEventListener(
                "error",
                () => void this.finish("Call connection failed."),
                events
            );
            const sdp = await browserOffer(peer, signal);
            const answer = await this.identity.verifiedOperation(
                (proof) =>
                    api.mira.voice.live.mutate(
                        { conversationId: this.id, sdp, chatAndTools: this.chatAndTools },
                        { signal: AbortSignal.any([signal, proof]) }
                    ),
                requiresStepUp,
                signal
            );
            if (signal.aborted) return;
            if (answer.saveCalls) this.notes = new CallNotes(this.id, this.queries);
            await peer.setRemoteDescription({ type: "answer", sdp: answer.sdp });
        } catch (error) {
            if (signal.aborted) return;
            const fallback = this.mic
                ? "Could not connect the call. Try again."
                : "Allow microphone access to call Mira.";
            void this.finish(error instanceof DashboardError ? error.message : fallback);
        }
    }

    /** Retry speaker playback when the browser requires another gesture.
     * @returns Completion of the playback attempt.
     */
    async play() {
        try {
            this.meter?.warmOutput();
            await this.audio.play();
            if (this.state.audioBlocked) {
                this.update({ audioBlocked: false });
                this.work.audioChanged();
            }
        } catch {
            if (!this.media.signal.aborted) {
                this.update({ audioBlocked: true });
                this.work.audioChanged();
            }
        }
    }

    /** Toggle outgoing microphone audio at the source, leaving Mira audible. */
    mute() {
        if (this.state.phase !== "live") return;
        const muted = !this.state.muted;
        for (const track of this.mic?.getAudioTracks() ?? []) track.enabled = !muted;
        this.update({ muted });
        this.work.audioChanged();
    }

    /** Use a caller-selected video source on the existing call.
     * @param source - Camera or screen. Press again to stop.
     * @param flip - Switch the active camera to its opposite facing mode.
     */
    share(source: VideoSource, flip = false) {
        if (this.state.phase !== "live" || !this.video) return;
        const current = this.state.sharing;
        if (!flip && (current?.source === source || this.state.capturing === source)) {
            this.stopSharing();
            return;
        }
        this.video.stop();
        this.update({ capturing: source });
        void this.video.share(source, flip && !current?.rear);
    }

    /** Stop sharing even while a capture picker is open. */
    stopSharing() {
        this.video?.stop();
    }

    private append(kind: string, id: string | null, content: string, reply?: string) {
        if (this.media.signal.aborted || this.channel?.readyState !== "open") return;
        try {
            if (kind === "commentary") this.meter?.prime();
            const event = crypto.randomUUID();
            this.channel.send(
                JSON.stringify({
                    type: "session." + kind + ".append",
                    event_id: event,
                    delegation_id: id,
                    content,
                })
            );
            if (kind === "commentary") this.words.commentary(event, reply);
            return event;
        } catch {
            void this.finish("Call disconnected.");
            return;
        }
    }

    private connected() {
        if (this.state.phase !== "connecting") return;
        clearTimeout(this.timeout);
        const slot = this.slot;
        if (slot && slot.currentDirection === "sendonly")
            this.video = new CallVideo(slot.sender, (sharing, error = "") => {
                if (sharing || this.state.sharing)
                    this.append(
                        "instructions",
                        null,
                        sharing
                            ? "The caller is now sharing their " +
                                  sharing.source +
                                  ". Use new frames. Do not announce the change."
                            : "Sharing stopped. Earlier images are history. You have no live view. Do not announce the change."
                    );
                this.update({ sharing, capturing: undefined, error });
            });
        for (const track of this.mic?.getAudioTracks() ?? []) track.enabled = true;
        this.update({
            phase: "live",
            startedAt: performance.now(),
            videoAvailable: !!this.video,
        });
        let nextSave = 5;
        this.clock = setInterval(() => {
            const seconds = this.elapsed();
            if (seconds !== this.state.seconds) this.update({ seconds });
            if (seconds >= nextSave) {
                nextSave = seconds + (this.state.noteFailed ? 25 : 5);
                this.words.collect(this.notes?.append);
                void this.saveMessages();
            }
        }, 1000);
    }

    private async saveMessages() {
        if (!this.notes) return;
        const saved = await this.notes.save(this.media.signal);
        if (!this.media.signal.aborted && this.state.noteFailed === saved)
            this.update({ noteFailed: !saved });
    }

    private elapsed() {
        return this.state.startedAt
            ? Math.max(
                  this.usage,
                  Math.floor((performance.now() - this.state.startedAt) / 1000)
              )
            : 0;
    }

    private receive(raw: unknown) {
        if (typeof raw !== "string" || this.finishing || this.lifetime.signal.aborted)
            return;
        try {
            const message: unknown = JSON.parse(raw);
            if (!v.is(v.object({ type: v.string() }), message)) return;
            switch (message.type) {
                case "session.started": {
                    this.connected();
                    break;
                }
                case "session.input_transcript.delta":
                case "session.output_transcript.delta": {
                    const fragment = v.parse(caption, message);
                    if (!fragment.delta || fragment.start_ms > fragment.end_ms) return;
                    const caller = message.type === "session.input_transcript.delta";
                    if (caller && fragment.delta.trim()) this.meter?.prime();
                    const speaker = caller ? "caller" : "mira";
                    this.words.append(speaker, fragment);
                    this.work.observe(caller, fragment);
                    this.notify();
                    break;
                }
                case "session.commentary.appended": {
                    if (
                        v.is(
                            v.object({
                                client_event_id: v.string(),
                                end_ms: v.nullish(v.number()),
                            }),
                            message
                        )
                    ) {
                        this.words.accepted(message.client_event_id, message.end_ms);
                        this.work.acknowledge(message.client_event_id);
                    }
                    break;
                }
                case "session.delegation.created": {
                    const request = v.parse(delegation, message);
                    if (this.state.phase === "live")
                        this.work.delegate(request.delegation.id, request.offset_ms);
                    break;
                }
                case "session.closed":
                case "session.usage.updated": {
                    if (
                        v.is(
                            v.object({ usage: v.object({ seconds: v.number() }) }),
                            message
                        )
                    )
                        this.usage = Math.max(
                            this.usage,
                            Math.floor(message.usage.seconds)
                        );
                    if (message.type === "session.closed") void this.finish("");
                    break;
                }
                case "error": {
                    if (this.state.phase === "connecting")
                        void this.finish("Mira could not start this call.");
                    else
                        this.update({
                            error: "A call update failed. Check chat for the result.",
                        });
                }
            }
        } catch {
            this.update({ error: "Could not read a call event." });
        }
    }

    private silence() {
        this.media.abort();
        clearInterval(this.clock);
        clearTimeout(this.lost);
        clearTimeout(this.timeout);
        this.stopSharing();
        this.video = undefined;
        release(this.mic);
        this.mic = undefined;
        this.audio.pause();
        this.audio.srcObject = null;
        this.meter?.close();
        this.meter = undefined;
    }

    /** Stop capture immediately, then drain final captions for a short bounded interval. */
    hangUp() {
        if (this.media.signal.aborted) return;
        const live = this.state.phase === "live";
        this.silence();
        this.update({ phase: "ending", card: undefined });
        if (live && this.channel?.readyState === "open") {
            try {
                this.channel.send(
                    JSON.stringify({
                        type: "session.close",
                        event_id: crypto.randomUUID(),
                    })
                );
                this.timeout = setTimeout(
                    () => void this.finish("Call close was not confirmed."),
                    4000
                );
                return;
            } catch {
                // A simultaneous connection failure still releases all resources.
            }
        }
        void this.finish(live ? "Call disconnected." : "");
    }

    private async finish(error: string) {
        if (this.finishing || this.lifetime.signal.aborted) return;
        this.finishing = true;
        this.silence();
        this.channel?.close();
        this.peer?.close();
        const seconds = this.elapsed();
        this.update({
            phase: "ending",
            seconds,
            error,
            audioBlocked: false,
            card: undefined,
        });
        this.words.collect(this.notes?.append, Infinity);
        const saved = !this.notes || (await this.notes.save(this.lifetime.signal));
        this.update({ phase: "ended", noteFailed: !saved });
    }

    /** Retry only unsaved messages after the operator has checked the original chat.
     * @returns Completion of the verified, idempotent save.
     */
    async retrySave() {
        if (!this.notes || this.state.phase !== "ended" || !this.state.noteFailed) return;
        this.update({ phase: "ending" });
        const saved = await this.notes.save(this.lifetime.signal, this.identity);
        this.update({ phase: "ended", noteFailed: !saved });
    }

    /** Close all devices and work observers immediately when the authenticated shell disappears. */
    dispose() {
        this.lifetime.abort();
        this.silence();
        this.channel?.close();
        this.peer?.close();
        this.listeners.clear();
    }
}
