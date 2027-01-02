type Route = {
    player: HTMLAudioElement;
    stream: MediaStream;
    node: AudioWorkletNode;
    input: MediaStreamAudioSourceNode;
    open: boolean;
};

/** Remote audio only. Local microphone tracks never enter this graph. */
export class VoiceOutput {
    protected readonly audio = new AudioContext();
    private prepared = false;
    private timeout: ReturnType<typeof setTimeout> | undefined;
    private route: Route | undefined;

    /** Start loading during the initiating gesture, alongside WebRTC setup. */
    constructor() {
        void this.audio.resume().catch(() => {});
        void this.prepare();
        this.audio.addEventListener?.("statechange", () => {
            if (this.audio.state !== "running" && this.route) this.bypass(this.route);
        });
    }

    private async prepare() {
        if (!this.audio.audioWorklet) return;
        try {
            await this.audio.audioWorklet.addModule(
                new URL("speaker.worklet.ts", import.meta.url)
            );
            this.prepared = true;
        } catch {
            // The plain WebRTC element remains available.
        }
    }

    private bypass(route: Route) {
        if (this.route !== route) return;
        if (this.timeout) return;
        this.reset();
        if (route.player.srcObject === route.stream && route.open)
            route.player.muted = false;
    }

    /** Keep the real remote track on a playing media element. Chromium needs
     * that sink to pull samples even when the Web Audio path is audible.
     * @param player - Existing call or Realtime player.
     * @param stream - Remote track bound to that player.
     */
    prepareSpeaker(player: HTMLAudioElement, stream: MediaStream) {
        this.reset();
        if (!this.prepared || this.audio.state !== "running") return;
        try {
            const node = new AudioWorkletNode(this.audio, "mira-call-speaker", {
                channelCount: 1,
                channelCountMode: "explicit",
                outputChannelCount: [1],
            });
            const input = this.audio.createMediaStreamSource(stream);
            const route = { player, stream, node, input, open: false };
            node.addEventListener("processorerror", () => this.bypass(route), {
                once: true,
            });
            this.route = route;
            node.connect(this.audio.destination);
            player.muted = true;
        } catch {
            this.reset();
        }
    }

    /** Attach only an admitted remote source. Playback requires a separate start. */
    accept() {
        const route = this.route;
        if (route) route.input.connect(route.node);
    }

    /** Open the speaker after the matching start event.
     * @param player - Already playing element used directly on limited browsers.
     */
    play(player: HTMLAudioElement) {
        const route = this.route;
        if (!route) {
            player.muted = false;
            return;
        }
        route.open = true;
        route.node.port.postMessage("play");
    }

    /** Let the sink wake up while the caller speaks or a reply is being prepared. */
    prime() {
        this.route?.node.port.postMessage("prime");
    }

    /** Keep a completed response audible until its last local samples have played.
     * @param done - Advance the current queue unless playback has been cancelled.
     */
    drain(done: () => void) {
        const route = this.route;
        if (!route?.open) {
            done();
            return;
        }
        if (this.timeout) return;
        const finish = () => {
            if (route !== this.route) return;
            this.reset();
            done();
        };
        route.node.port.addEventListener(
            "message",
            ({ data }: MessageEvent<unknown>) => {
                if (data === "drained") finish();
            },
            { once: true }
        );
        route.node.port.start();
        this.timeout = setTimeout(finish, 1800);
        route.node.port.postMessage("drain");
    }

    /** Drop the entire local queue immediately on stop, retry or replacement. */
    reset() {
        clearTimeout(this.timeout);
        this.timeout = undefined;
        const route = this.route;
        this.route = undefined;
        if (!route) return;
        route.input.disconnect();
        route.node.disconnect();
        route.node.port.postMessage("stop");
    }

    /** Release the context and stop any currently buffered sound. */
    close() {
        this.reset();
        void this.audio.close().catch(() => {});
    }
}
