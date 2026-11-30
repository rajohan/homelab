import type { MiraAttachment } from "./mira";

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
