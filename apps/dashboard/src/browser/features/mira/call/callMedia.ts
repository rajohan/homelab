import { VoiceOutput } from "./voiceOutput";

export type VideoSource = "camera" | "screen";
export type Sharing = {
    readonly source: VideoSource;
    readonly stream: MediaStream;
    readonly rear: boolean;
};

/** Negotiate H.264 once without turning on a camera. Audio still works without video.
 * @param peer - The call's browser connection before the initial offer.
 * @returns The video slot when the browser supports a compatible codec.
 */
export function videoSlot(peer: RTCPeerConnection) {
    const codecs = globalThis.RTCRtpSender?.getCapabilities?.("video")?.codecs.filter(
        (codec) => codec.mimeType.toLowerCase() === "video/h264"
    );
    if (!codecs?.length || !peer.addTransceiver) return;
    const slot = peer.addTransceiver("video", { direction: "sendonly" });
    try {
        slot.setCodecPreferences?.(codecs);
    } catch {
        // A browser can advertise H.264 but reject an explicit codec order.
        // The default offer still includes it. Check the negotiated direction.
    }
    return slot;
}

/** Gather ICE candidates for the single HTTP exchange.
 * @param peer - A call with the microphone and optional video slot attached.
 * @param signal - Hang-up or connection timeout.
 * @returns The complete local session description.
 */
export async function browserOffer(peer: RTCPeerConnection, signal: AbortSignal) {
    await peer.setLocalDescription(await peer.createOffer());
    if (peer.iceGatheringState !== "complete") {
        await new Promise<void>((resolve) => {
            const finish = () => {
                clearTimeout(timer);
                peer.removeEventListener("icegatheringstatechange", check);
                signal.removeEventListener("abort", finish);
                resolve();
            };
            const check = () => {
                if (peer.iceGatheringState === "complete") finish();
            };
            const timer = setTimeout(finish, 8000);
            peer.addEventListener("icegatheringstatechange", check);
            signal.addEventListener("abort", finish, { once: true });
            if (signal.aborted) finish();
        });
    }
    signal.throwIfAborted();
    const sdp = peer.localDescription?.sdp;
    if (!sdp || peer.iceGatheringState !== "complete")
        throw new Error("Could not prepare the call. Check your network and try again.");
    return sdp;
}

/** Release every device, including a capture granted after hang-up.
 * @param stream - Local media owned exclusively by this call.
 */
export function release(stream?: MediaStream) {
    for (const track of stream?.getTracks() ?? []) track.stop();
}

/** One replaceable video sender. Browser permission prompts can outlive a call. */
export class CallVideo {
    private revision = 0;
    private current: Sharing | undefined;
    private pending: MediaStream | undefined;
    private readonly sender: RTCRtpSender;
    private readonly show: (sharing?: Sharing, error?: string) => void;

    /** Bind capture changes to the original call.
     * @param sender - The negotiated video sender.
     * @param show - Update the preview, activity indicator and voice model together.
     */
    constructor(sender: RTCRtpSender, show: (sharing?: Sharing, error?: string) => void) {
        this.sender = sender;
        this.show = show;
    }

    /** Start or switch a video source from a click. Never request system audio.
     * @param source - Camera or the caller's own screen selection.
     * @param rear - Prefer the rear camera on mobile.
     * @returns Completion of the permission prompt and replacement, even on cancellation.
     */
    async share(source: VideoSource, rear = false) {
        const token = this.revision;
        try {
            const video = {
                width: { ideal: 1280 },
                height: { ideal: 720 },
                frameRate: { ideal: 12, max: 24 },
            };
            const stream =
                source === "screen"
                    ? await navigator.mediaDevices.getDisplayMedia({
                          video,
                          audio: false,
                      })
                    : await navigator.mediaDevices.getUserMedia({
                          video: {
                              ...video,
                              facingMode: { ideal: rear ? "environment" : "user" },
                          },
                          audio: false,
                      });
            if (token !== this.revision) return release(stream);
            this.pending = stream;
            const track = stream.getVideoTracks()[0];
            if (!track) throw new Error("Missing video track.");
            track.addEventListener(
                "ended",
                () => {
                    if (token === this.revision) this.stop();
                },
                { once: true }
            );
            await this.sender.replaceTrack(track);
            if (token !== this.revision) return release(stream);
            if (track.readyState !== "live") throw new Error("Video capture ended.");
            this.pending = undefined;
            this.current = {
                source,
                stream,
                rear:
                    track.getSettings().facingMode === "environment" ||
                    (rear && !track.getSettings().facingMode),
            };
            this.show(this.current);
        } catch (error) {
            if (token !== this.revision) return;
            this.stop();
            const cancelled =
                source === "screen" &&
                error instanceof DOMException &&
                (error.name === "NotAllowedError" || error.name === "AbortError");
            const description =
                source === "screen"
                    ? "Screen sharing is unavailable. You can keep talking."
                    : "Could not open the camera. Check camera permissions.";
            this.show(undefined, cancelled ? "" : description);
        }
    }

    /** Invalidate permission prompts and stop captured tracks before doing any asynchronous work. */
    stop() {
        this.revision++;
        release(this.pending);
        this.pending = undefined;
        release(this.current?.stream);
        this.current = undefined;
        void this.sender.replaceTrack(null).catch(() => {});
        this.show();
    }
}

/** Audio for one call. The microphone connects only to the level meter. */
export class CallMeter extends VoiceOutput {
    private readonly analyser = this.audio.createAnalyser();
    private readonly values = new Float32Array(512);
    private readonly microphone = this.audio.createAnalyser();
    private readonly recent = new Float32Array(16_384);
    private output?: OscillatorNode;

    /** Create a local meter without connecting the microphone to the output. */
    constructor() {
        super();
        this.analyser.fftSize = this.values.length;
        this.microphone.fftSize = this.recent.length;
    }

    /** Route Mira's audio immediately for a connected full-duplex call.
     * @param player - Browser element bound to the peer connection.
     * @param stream - Remote speech from that connection.
     */
    speaker(player: HTMLAudioElement, stream: MediaStream) {
        if (this.audio.state !== "closed")
            this.audio.createMediaStreamSource(stream).connect(this.analyser);
        this.prepareSpeaker(player, stream);
        this.accept();
        this.play(player);
    }

    /** Keep local output open while the call connects and between replies. */
    warmOutput() {
        if (this.audio.state === "closed") return;
        if (this.audio.state === "suspended") void this.audio.resume().catch(() => {});
        if (this.output) return;
        try {
            // A silent graph can be suspended. Use a local signal at -66 dBFS
            // below the speech band, separate from both tracks and the meter.
            const source = this.audio.createOscillator();
            source.frequency.value = 30;
            const level = this.audio.createGain();
            level.gain.value = 0.0005;
            source.connect(level).connect(this.audio.destination);
            source.start();
            this.output = source;
        } catch {
            // Optional on browsers with limited Web Audio support.
        }
    }
    /** Measure the microphone separately so playback cannot extend a caller turn.
     * @param stream - The live call's existing local microphone stream.
     */
    listen(stream: MediaStream) {
        if (this.audio.state === "closed") return;
        const input = this.audio.createMediaStreamSource(stream);
        input.connect(this.analyser);
        input.connect(this.microphone);
    }

    /** Allow one caption grace period when the microphone still has speech-level audio.
     * @returns A timing hint only. The transcript remains the only source of words.
     */
    speaking() {
        this.microphone.getFloatTimeDomainData(this.recent);
        let power = 0;
        for (const sample of this.recent) power += sample * sample;
        return power / this.recent.length > 0.0001;
    }
    /** Measure the current combined volume.
     * @returns Normalized root mean square level for the waveform.
     */
    level() {
        this.analyser.getFloatTimeDomainData(this.values);
        let power = 0;
        for (const value of this.values) power += value * value;
        return Math.min(1, Math.sqrt(power / this.values.length) * 6);
    }
    /** Release all audio nodes when the call ends. */
    override close() {
        this.output?.stop();
        super.close();
    }
}
