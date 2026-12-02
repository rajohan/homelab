import { createHash, randomUUID } from "node:crypto";
import { constants } from "node:fs";
import { lstat, open, readdir, rename, unlink } from "node:fs/promises";
import path from "node:path";
import { Transform } from "node:stream";
import { pipeline } from "node:stream/promises";

import type { WorkspaceContainer } from "./workspaceContainer";

const store = "/var/lib/mira/workspaces";
const maxArchive = 96 * 1024 * 1024;
const maxCount = 12;
const week = 7 * 86_400_000;
const archivePattern = /^([a-f0-9]{64})\.tar\.gz$/;
const revisionSize = 41;

function key(owner: string, conversation: string) {
    return createHash("sha256")
        .update(JSON.stringify([owner, conversation]))
        .digest("hex");
}

/** Retire expired source checkpoints, including abandoned partial writes, even when the host is idle.
 * @returns The number of retained conversations.
 */
export async function sweepWorkspaceCheckpoints() {
    const entries = await readdir(store, { withFileTypes: true });
    let count = 0;
    for (const entry of entries) {
        if (!entry.isFile()) continue;
        const archive = archivePattern.test(entry.name);
        if (!archive && !/^[a-f0-9]{64}\.[a-f0-9-]{36}\.tmp$/.test(entry.name)) continue;
        const name = path.join(store, entry.name);
        const stat = await lstat(name);
        const age = Date.now() - stat.mtimeMs;
        if (age > (archive ? week : 3_600_000)) await unlink(name);
        else if (archive) count++;
    }
    return count;
}

/** Resolve only the authenticated conversation's retained checkout; enforce a hard total capacity before creating a new one.
 * @param owner - Owner derived from the current database lease.
 * @param conversation - Conversation derived from the same lease.
 * @returns The base revision and an optional archive stream owned by the caller.
 */
export async function workspaceCheckpoint(owner: string, conversation: string) {
    const name = path.join(store, key(owner, conversation) + ".tar.gz");
    const count = await sweepWorkspaceCheckpoints();
    const file = await open(
        name,
        constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK
    ).catch((error: NodeJS.ErrnoException) => {
        if (error.code !== "ENOENT") throw error;
        return null;
    });
    if (!file) {
        if (count >= maxCount) throw new Error("Retained workspaces are at capacity.");
        return { name, revision: "refs/heads/main", input: null };
    }
    try {
        const stats = await file.stat();
        if (
            !stats.isFile() ||
            stats.size <= revisionSize ||
            stats.size > maxArchive + revisionSize
        )
            throw new Error("Invalid retained workspace.");
        const bytes = Buffer.alloc(revisionSize);
        const header = await file.read(bytes, 0, revisionSize, 0);
        if (
            header.bytesRead !== revisionSize ||
            !/^[0-9a-f]{40}\n$/.test(bytes.toString("ascii"))
        )
            throw new Error("Invalid retained revision.");
        return {
            name,
            revision: bytes.subarray(0, 40).toString("ascii"),
            input: file.createReadStream({ start: revisionSize, end: stats.size - 1 }),
        };
    } catch (error) {
        await file.close();
        throw error;
    }
}

/** Atomically replace a checkpoint only when Docker completed the full archive within the size and time limits.
 * @param guest - Current live, offline conversation workspace.
 * @param name - Path returned by workspaceCheckpoint for this lease.
 * @param revision - Original public checkout actually installed by the broker.
 * @param signal - Cleanup or save deadline.
 */
export async function saveWorkspaceCheckpoint(
    guest: WorkspaceContainer,
    name: string,
    revision: string,
    signal: AbortSignal
) {
    if (
        !/^[0-9a-f]{40}$/.test(revision) ||
        path.dirname(name) !== store ||
        !archivePattern.test(path.basename(name))
    )
        throw new Error("Invalid workspace checkpoint destination.");
    const temp = name.replace(/\.tar\.gz$/, "." + randomUUID() + ".tmp");
    const file = await open(
        temp,
        constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | constants.O_NOFOLLOW,
        0o600
    );
    try {
        await file.writeFile(revision + "\n");
        let size = 0;
        const bound = new Transform({
            transform(chunk: Buffer, _encoding, callback) {
                size += chunk.length;
                callback(
                    size > maxArchive
                        ? new Error("The retained workspace exceeds 96 MiB.")
                        : null,
                    chunk
                );
            },
        });
        const writing = pipeline(bound, file.createWriteStream({ autoClose: true }), {
            signal,
        });
        try {
            await Promise.all([writing, guest.save(bound, signal)]);
        } finally {
            bound.destroy();
            await writing.catch(() => {});
        }
        if (!size) throw new Error("Empty workspace archive.");
        await rename(temp, name);
    } finally {
        await file.close();
        await unlink(temp).catch((error: NodeJS.ErrnoException) => {
            if (error.code !== "ENOENT") throw error;
        });
    }
}
