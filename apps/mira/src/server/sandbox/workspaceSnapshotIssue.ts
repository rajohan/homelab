import * as v from "valibot";

import { sandboxPathSchema } from "./edits";

const messages = {
    base: "The selected base commit is unavailable in this workspace.",
    binary: "Only UTF-8 text files without binary control bytes can be published.",
    mode: "The publication check cannot capture a file mode change.",
    type: "Only regular text files can be published. Symlinks and special files cannot be included.",
    path: "The change contains a path unsupported by the publication check.",
    count: "The publication check accepts up to 20 changed paths per plan.",
    size: "A source file exceeds the 16 MiB limit per path.",
    tree: "The selected source files exceed the 32 MiB limit. Split the change.",
    plan: "The edit plan exceeds the checked text limits. Split it into smaller changes.",
    empty: "The workspace has no changes relative to this commit.",
} as const;
type Issue = { reason: keyof typeof messages; path?: string };

/** A known publication constraint safe to return through the isolated workspace broker. */
export class WorkspaceSnapshotError extends Error {
    readonly issue: Issue;

    /** Describe a known capture limitation without copying guest output.
     * @param reason - Supported diagnostic.
     * @param path - Optional affected repository-relative path.
     */
    constructor(reason: Issue["reason"], path?: string) {
        const validPath = path !== undefined && v.is(sandboxPathSchema, path);
        super(messages[reason] + (validPath ? " Path: " + path : ""));
        this.issue = validPath ? { reason, path } : { reason };
    }
}

/** Read an untrusted guest response without forwarding arbitrary messages or process output.
 * @param value - Parsed guest or broker JSON envelope.
 * @returns Local diagnostic from the supported reason and validated path, if present.
 */
export function readWorkspaceSnapshotIssue(
    value: unknown
): WorkspaceSnapshotError | null {
    if (!value || typeof value !== "object" || !("snapshotIssue" in value)) return null;
    const issue = value.snapshotIssue;
    if (!issue || typeof issue !== "object" || !("reason" in issue)) return null;
    const reason = issue.reason;
    if (typeof reason !== "string" || !Object.hasOwn(messages, reason)) return null;
    if ("path" in issue && !v.is(sandboxPathSchema, issue.path)) return null;
    return new WorkspaceSnapshotError(
        reason as Issue["reason"],
        "path" in issue && typeof issue.path === "string" ? issue.path : undefined
    );
}
