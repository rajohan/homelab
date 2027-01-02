import type { MiraMessage } from "@homelab/contracts/mira";

/** One fragment on the Live clock, independent of delivery time. */
export interface Fragment {
    readonly start_ms: number;
    readonly end_ms: number;
    readonly delta: string;
    readonly client_event_id?: string | null | undefined;
}

type Speaker = "caller" | "mira";
type Caption = Fragment & {
    speaker: Speaker;
    id: string;
    createdAt: string;
    cue: Commentary | undefined;
};
type Commentary = { event: string; reply: string | null; after?: number };
export interface SpokenLine {
    readonly id: string;
    readonly text: string;
    readonly speaker: Speaker;
    readonly spokenFor?: string;
}

type Prompt = { text: string; start: number; end: number };

export type CallerTurn = SpokenLine & {
    readonly start: number;
    readonly end: number;
    readonly prompt?: Prompt | undefined;
};

const gap = 2400;
// Live sends independent streams. While it looks at a frame or waits for a
// delegation, even a single word of output can span several save intervals.
const outputGrace = 24_000;
const maxLength = 32_000;

type Group = {
    first: Caption;
    parts: Caption[];
    end: number;
    text: string;
    clipped: boolean;
    cue: Commentary | undefined;
};

function unfinished(group: Group) {
    return !/[.!?…。！？]["'»”)]*$/u.test(group.text.trimEnd());
}

// Keep prompts and separately identified speech out of the alternate text.
// An untagged introduction can belong to the readback that follows it.
function continues(last: Group, item: Caption) {
    const cue = item.cue;
    if (!cue) {
        return (
            !last.cue || !item.client_event_id || last.cue.event === item.client_event_id
        );
    }
    if (cue.reply === null || last.cue) return false;
    return last.parts.every(
        (part) => !part.client_event_id || part.client_event_id === cue.event
    );
}

function groups(parts: Caption[]) {
    const result: Group[] = [];
    const latest: Partial<Record<Speaker, Group>> = {};
    let previous: Group | undefined;
    for (const item of parts) {
        const last = latest[item.speaker];
        // A final mark from one speaker can overlap the next speaker's
        // first words. It belongs to the preceding sentence, not a new row.
        if (
            last &&
            last !== previous &&
            item.start_ms - last.end <= 600 &&
            /^[.!?…,\s]+$/u.test(item.delta) &&
            last.text.length + item.delta.length <= maxLength
        ) {
            last.parts.push(item);
            last.text += item.delta;
            last.end = Math.max(last.end, item.end_ms);
            continue;
        }
        // Each speaker can keep talking during a brief overlap. Keep the
        // short microphone boundary even when Mira's output is delayed.
        const adjacent =
            last &&
            (!item.cue || last === previous) &&
            continues(last, item) &&
            ((last === previous && item.start_ms - last.end <= gap) ||
                (unfinished(last) &&
                    item.start_ms - last.end <=
                        (item.speaker === "mira" ? outputGrace : gap) &&
                    (last === previous ||
                        (previous && previous.first.start_ms <= last.end))));
        const space =
            adjacent &&
            item.speaker === "mira" &&
            (/[.!?]$/u.test(last.text) ||
                (item.start_ms - last.end >= 500 && /\p{Ll}$/u.test(last.text))) &&
            /^\p{Lu}/u.test(item.delta)
                ? " "
                : "";
        if (
            adjacent &&
            last.text.length + space.length + item.delta.length <= maxLength
        ) {
            last.parts.push(item);
            last.text += space + item.delta;
            last.cue ??= item.cue;
            last.end = Math.max(last.end, item.end_ms);
            previous = last;
        } else {
            if (adjacent) last.clipped = true;
            const next = {
                first: item,
                parts: [item],
                end: item.end_ms,
                text: item.delta,
                cue: item.cue,
                clipped: Boolean(adjacent),
            };
            latest[item.speaker] = next;
            result.push(next);
            previous = next;
        }
    }
    return result;
}

function bubble({ first, text, cue }: Group): MiraMessage {
    return {
        id: first.id,
        speechId: first.id,
        ...(cue?.reply && { spokenFor: cue.reply }),
        createdAt: first.createdAt,
        content: text.trim(),
        state: "streaming",
        role: first.speaker === "caller" ? "user" : "assistant",
        attachmentIds: [],
    };
}

function settled(turns: Group[], now: number, offset?: number) {
    if (offset === Infinity) return turns;
    if (offset !== undefined) {
        // Save a finished question before the answer, including when the
        // caller talked over its last words. Leave open output untouched.
        const caller = turns.findLast((turn) => turn.first.speaker === "caller");
        if (!caller) return [];
        return turns.filter(
            (turn) =>
                turn.first.speaker === "caller" ||
                turn.end <= caller.first.start_ms ||
                (turn.first.start_ms <= caller.first.start_ms && !unfinished(turn))
        );
    }
    // Preserve the order of overlapping speakers during a periodic save.
    const firstOpen = turns.findIndex((turn, index) => {
        const next = turns[index + 1];
        const open =
            turn.first.speaker === "mira" &&
            (!next || next.first.start_ms < turn.end) &&
            unfinished(turn);
        return turn.end > now - (open ? outputGrace : 5500);
    });
    return firstOpen === -1 ? turns : turns.slice(0, firstOpen);
}

/** Give live speech and its stored chat message one identity, even across retries. */
export class CallTranscript {
    private parts: Caption[] = [];
    private through = -1;
    private question: Prompt | undefined;
    private latestAt = performance.now();
    private latestEnd = 0;
    private recent: MiraMessage[] = [];
    private visible: MiraMessage[] = [];
    private cue: Commentary | undefined;

    /** Read provisional messages for this chat only. A server receipt replaces each by ID.
     * @returns The same snapshot until a speaker's words change.
     */
    snapshot = () => this.visible;

    /** Remember the purpose of the next spoken turn, locally to this call.
     * @param event - Outbound commentary identifier, unique even on a retry.
     * @param reply - The public reply being presented. Cards have no reply.
     */
    commentary(event: string, reply?: string) {
        this.cue = { event, reply: reply ?? null };
    }

    /** Mark the earliest possible output for the current commentary.
     * @param event - Provider receipt for the original command.
     * @param end - Its position on the call clock when available.
     */
    accepted(event: string, end?: number | null) {
        if (this.cue?.event === event) this.cue.after = end ?? this.callTime();
    }

    private callTime() {
        return this.latestEnd + (performance.now() - this.latestAt);
    }

    private takeCue(speaker: Speaker, fragment: Fragment) {
        const cue = this.cue;
        if (!cue || !/[\p{L}\p{N}]/u.test(fragment.delta)) return;
        if (speaker === "caller") {
            this.cue = undefined;
            return;
        }
        // Live can echo the command ID directly or acknowledge it separately.
        // A receipt alone is not a spoken message. Consume it only once, on
        // actual output, and never cross a new prompt or caller interruption.
        if (fragment.client_event_id !== cue.event) {
            if (cue.after === undefined || fragment.start_ms < cue.after) return;
            // When output has no ID, only the next utterance inside the
            // existing caption grace period can belong to this receipt.
            if (fragment.client_event_id || fragment.start_ms - cue.after > outputGrace) {
                this.cue = undefined;
                return;
            }
        }
        this.cue = undefined;
        return cue;
    }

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
            cue: this.takeCue(speaker, fragment),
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
        const now = this.callTime();
        // A short word and its final punctuation can arrive in separate
        // deltas on either side of a delegation. Keep the question mark in
        // "yes?" and never extend a captured turn into another word.
        let tail = false;
        const available =
            offset === undefined
                ? this.parts
                : this.parts.filter((part) => {
                      if (part.speaker === "mira") return true;
                      tail =
                          part.start_ms <= offset ||
                          (tail &&
                              part.end_ms <= offset + 600 &&
                              /^[.!?…,\s]+$/u.test(part.delta));
                      return tail;
                  });
        const ready = settled(groups(available), now, offset);
        const sealed = new Set(ready.flatMap((turn) => turn.parts));
        this.parts = this.parts.filter((part) => !sealed.has(part));
        let request: CallerTurn | undefined;
        for (const group of ready) {
            const { first } = group;
            const line = {
                id: first.id,
                speaker: first.speaker,
                text: group.text.trim(),
                ...(group.cue?.reply && { spokenFor: group.cue.reply }),
            };
            if (!line.text) continue;
            this.recent.push(bubble(group));
            save?.(line);
            const question = this.question;
            this.question =
                first.speaker === "mira" && !group.clipped && line.text.endsWith("?")
                    ? { text: line.text, start: first.start_ms, end: group.end }
                    : undefined;
            if (first.speaker === "caller" && offset !== undefined)
                request =
                    offset - group.end <= gap &&
                    /[\p{L}\p{N}]/u.test(line.text) &&
                    first.start_ms > this.through &&
                    !group.clipped &&
                    line.text.length <= 8000
                        ? {
                              ...line,
                              start: first.start_ms,
                              end: group.end,
                              prompt:
                                  question &&
                                  first.start_ms >= question.end &&
                                  group.end - question.end <= 30_000
                                      ? question
                                      : undefined,
                          }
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
