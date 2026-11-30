import * as v from "valibot";

import type { MiraAttachment } from "./mira";
import { idSchema } from "./operations";

export const miraChatFileCursorSchema = v.strictObject({
    id: idSchema,
    createdAt: v.pipe(v.string(), v.isoTimestamp()),
});
export type MiraChatFileCursor = v.InferOutput<typeof miraChatFileCursorSchema>;

/** Confirmed edit of one assigned worktree file. Counts are absent when the comparison exceeded its budget. */
export interface MiraChatFileChange {
    path: string;
    operation: "added" | "modified" | "deleted";
    additions: number | null;
    deletions: number | null;
    patchId?: string;
}

export interface MiraChatFileEntry {
    id: string;
    kind: "workspace" | "check" | "attachment";
    change: MiraChatFileChange | null;
    file: MiraAttachment | null;
}
