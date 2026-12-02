import { sandboxTextBoundary } from "./edits";

/** Calculate compact ordered edits using unchanged lines as anchors.
 * @param before - Exact UTF-8-decoded base text.
 * @param after - Desired text, including its final newline.
 * @returns Replacements at Unicode-safe UTF-16 offsets in the original.
 */
export function textSplices(before: string, after: string) {
    const offsets = new Map<string, number>();
    for (let start = 0; start < before.length;) {
        const end = before.indexOf("\n", start);
        if (end === -1) break;
        const line = before.slice(start, end);
        offsets.set(line, offsets.has(line) ? -1 : start);
        start = end + 1;
    }
    let oldOffset = 0;
    let newOffset = 0;
    const edits: { start: number; deleteCount: number; insert: string }[] = [];
    const recordChange = (nextOld: number, nextNew: number) => {
        let oldStart = oldOffset,
            oldEnd = nextOld,
            newStart = newOffset,
            newEnd = nextNew;
        while (
            oldStart < oldEnd &&
            newStart < newEnd &&
            before[oldStart] === after[newStart]
        ) {
            oldStart++;
            newStart++;
        }
        while (
            oldEnd > oldStart &&
            newEnd > newStart &&
            before[oldEnd - 1] === after[newEnd - 1]
        ) {
            oldEnd--;
            newEnd--;
        }
        if (oldStart === oldEnd && newStart === newEnd) return;
        // Splice boundaries use UTF-16 offsets but must preserve whole Unicode characters.
        if (oldStart > oldOffset && !sandboxTextBoundary(before, oldStart)) {
            oldStart--;
            newStart--;
        }
        if (oldEnd < nextOld && !sandboxTextBoundary(before, oldEnd)) {
            oldEnd++;
            newEnd++;
        }
        edits.push({
            start: oldStart,
            deleteCount: oldEnd - oldStart,
            insert: after.slice(newStart, newEnd),
        });
    };
    let aligned = 0;
    for (let pos = 0; pos < after.length;) {
        const end = after.indexOf("\n", pos);
        if (end === -1) break;
        const line = after.slice(pos, end);
        const unique = offsets.get(line);
        const oldEnd = aligned < before.length ? before.indexOf("\n", aligned) : -1;
        // An unchanged run of repeated lines is a usable anchor at the matching position.
        // Without it, a small edit at each end can include megabytes of unchanged text.
        const offset =
            oldEnd >= 0 &&
            oldEnd - aligned === line.length &&
            before.startsWith(line, aligned)
                ? aligned
                : unique;
        if (offset !== undefined && offset >= oldOffset) {
            recordChange(offset, pos);
            oldOffset = offset + line.length + 1;
            newOffset = end + 1;
            aligned = oldOffset;
        } else aligned = oldEnd < 0 ? before.length : oldEnd + 1;
        pos = end + 1;
    }
    recordChange(before.length, after.length);
    return edits;
}
