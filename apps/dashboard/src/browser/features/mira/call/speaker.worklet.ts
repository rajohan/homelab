// AudioWorkletGlobalScope is a separate, single-module JavaScript context.
declare const sampleRate: number;
declare class AudioWorkletProcessor {
    readonly port: MessagePort;
}
declare function registerProcessor(
    name: string,
    implementation: typeof AudioWorkletProcessor
): void;

// The history contains only incoming speech. The audio clock keeps running
// while the page is in the background. No samples leave the processor.
class CallSpeaker extends AudioWorkletProcessor {
    private readonly history = new Float32Array(Math.ceil(sampleRate * 0.72));
    private position = 0;
    private quiet = sampleRate * 4;
    private idle = sampleRate * 4;
    private lag = 0;
    private lead = 0;
    private held = 0;
    private playing = false;
    private stopped = false;
    private drain = -1;

    constructor() {
        super();
        this.port.addEventListener("message", ({ data }: MessageEvent<unknown>) => {
            if (data === "prime") this.prime();
            if (data === "play") this.playing = true;
            if (data === "stop") this.stopped = true;
            if (data === "drain") this.drain = 0;
        });
        this.port.start();
        this.prime();
    }

    private prime() {
        if (this.idle >= sampleRate * 2) this.lead = this.history.length;
    }

    /** Process one mono render block without main-thread timers.
     * @param inputs - Only an admitted remote track. A missing track represents silence.
     * @param outputs - A single channel feeding the speaker.
     * @returns False once the owning player disconnects this processor.
     */
    process(inputs: Float32Array[][], outputs: Float32Array[][]) {
        if (this.stopped) return false;
        const input = inputs[0]?.[0];
        const output = outputs[0]![0]!;
        let peak = 0;
        if (input)
            for (let i = 0; i < input.length; i++)
                peak = Math.max(peak, Math.abs(input[i]!));

        // Usually a caller turn or an incoming update wakes the sink before
        // speech arrives. Buffer only what remains of an unfinished wake-up.
        if (peak > 0.001) {
            if (this.quiet >= this.history.length + 0.2 * sampleRate) {
                if (this.idle >= sampleRate * 4) this.prime();
                this.lag = this.lead;
            }
            this.quiet = 0;
        } else {
            this.quiet += output.length;
            if (this.quiet >= this.history.length + 0.2 * sampleRate) this.lag = 0;
        }
        this.idle = this.lead || peak > 0.001 ? 0 : this.idle + output.length;

        // Realtime's matching start event can trail the first media block.
        // Do not emit that response until the application opens its gate.
        if (!this.playing && (peak > 0.001 || this.held)) {
            this.held = Math.min(this.history.length, this.held + output.length);
            this.lag = Math.max(this.lag, this.held);
        }

        for (let i = 0; i < output.length; i++) {
            const sample = input ? input[i]! : 0;
            const index =
                (this.position + this.history.length - this.lag) % this.history.length;
            let play = this.lag ? this.history[index]! : sample;
            this.history[this.position] = sample;
            if (++this.position === this.history.length) this.position = 0;
            if (!this.playing) play = 0;
            if (this.lead) {
                const elapsed = this.history.length - this.lead;
                const ramp = Math.min(
                    1,
                    Math.min(elapsed, this.lead) / (0.04 * sampleRate)
                );
                play +=
                    0.006 * ramp * Math.sin((2 * Math.PI * 40 * elapsed) / sampleRate);
                this.lead--;
            }
            output[i] = play;
        }
        if (this.drain >= 0) {
            this.drain += output.length;
            if (
                this.drain > sampleRate * 0.2 &&
                this.quiet > this.lag + sampleRate * 0.2
            ) {
                this.port.postMessage("drained");
                this.drain = -1;
            }
        }
        return true;
    }
}

registerProcessor("mira-call-speaker", CallSpeaker);
