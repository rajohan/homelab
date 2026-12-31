import type { MiraMessage } from "@homelab/contracts/mira";

/** One fragment on the Live clock, independent of delivery time. */
export interface Fragment {
    readonly start_ms: number;
    readonly end_ms: number;
    readonly delta: string;
}

type Speaker = "caller" | "mira";
type Caption = Fragment & { speaker: Speaker; id: string; createdAt: string };
export interface SpokenLine {
    readonly id: string;
    readonly text: string;
    readonly speaker: Speaker;
}

export type CallerTurn = SpokenLine & { readonly start: number; readonly end: number };

const gap = 2400;
const maxLength = 32_000;

type Group = {
    first: Caption;
    end: number;
    text: string;
    clipped: boolean;
};

function groups(parts: Caption[]) {
    const result: Group[] = [];
    for (const item of parts) {
        const last = result.at(-1);
        const adjacent =
            last &&
            last.first.speaker === item.speaker &&
            item.start_ms - last.end <= gap;
        if (adjacent && last.text.length + item.delta.length <= maxLength) {
            last.text += item.delta;
            last.end = Math.max(last.end, item.end_ms);
        } else {
            if (adjacent) last.clipped = true;
            const next = {
                first: item,
                end: item.end_ms,
                text: item.delta,
                clipped: Boolean(adjacent),
            };
            result.push(next);
        }
    }
    return result;
}

function bubble({ first, text }: Group): MiraMessage {
    return {
        id: first.id,
        speechId: first.id,
        createdAt: first.createdAt,
        content: text.trim(),
        state: "streaming",
        role: first.speaker === "caller" ? "user" : "assistant",
        attachmentIds: [],
    };
}

/** Give live speech and its stored chat message one identity, even across retries. */
export class CallTranscript {
    private parts: Caption[] = [];
    private through = -1;
    private latestAt = 0;
    private latestEnd = 0;
    private recent: MiraMessage[] = [];
    private visible: MiraMessage[] = [];

    /** Read provisional messages for this chat only. A server receipt replaces each by ID.
     * @returns The same snapshot until a speaker's words change.
     */
    snapshot = () => this.visible;

    /** Insert a caption in order and update the ordinary chat bubbles.
     * @param speaker - Microphone or Mira.
     * @param fragment - Delta with its position in the call.
     */
    append(speaker: Speaker, fragment: Fragment) {
        const index = this.parts.findLastIndex(
            (item) => item.start_ms <= fragment.start_ms
        );
        this.parts.splice(index + 1, 0, {
            ...fragment,
            speaker,
            id: crypto.randomUUID(),
            createdAt: new Date().toISOString(),
        });
        this.latestEnd = Math.max(this.latestEnd, fragment.end_ms);
        this.latestAt = performance.now();
        this.refresh();
    }

    private refresh() {
        this.visible = [
            ...this.recent,
            ...groups(this.parts)
                .filter((g) => g.text.trim())
                .map((group) => bubble(group)),
        ];
    }

    /** Flush completed speech in small batches. Leave a grace interval for delayed
     * captions and client delegations. A delegation seals its request immediately.
     * @param save - Append finalized messages to chat, if enabled for this call.
     * @param offset - Delegation boundary, or infinity on hang-up.
     * @returns The exact spoken request for one delegation, if complete and recent.
     */
    collect(save?: (line: SpokenLine) => void, offset?: number): CallerTurn | undefined {
        if (offset !== undefined && offset <= this.through) return;
        const now = this.latestEnd + performance.now() - this.latestAt;
        const cutoff = offset ?? now - 5500;
        let count = this.parts.findIndex((item) => item.start_ms > cutoff);
        if (count < 0) count = this.parts.length;
        if (offset === undefined && count > 0) {
            // Keep any unfinished sentence on either stream until the next batch.
            const open = groups(this.parts).find(
                (group) => group.end > cutoff && !group.clipped
            );
            if (open) count = this.parts.indexOf(open.first);
        }
        const ready = groups(this.parts.splice(0, count));
        let request: CallerTurn | undefined;
        for (const group of ready) {
            const { first } = group;
            const line = {
                id: first.id,
                speaker: first.speaker,
                text: group.text.trim(),
            };
            if (!line.text) continue;
            this.recent.push(bubble(group));
            save?.(line);
            if (first.speaker === "caller" && offset !== undefined)
                request =
                    offset - group.end <= gap &&
                    first.start_ms > this.through &&
                    !group.clipped &&
                    line.text.length <= 8000
                        ? { ...line, start: first.start_ms, end: group.end }
                        : undefined;
        }
        if (offset !== undefined) this.through = offset;
        if (ready.length > 0) {
            this.recent = this.recent.slice(-12);
            this.refresh();
        }
        return request;
    }
}
