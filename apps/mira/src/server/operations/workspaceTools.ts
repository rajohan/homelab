import type { MiraChatFileChange } from "@homelab/contracts/miraChatChanges";
import type { MiraHostCommand } from "@homelab/contracts/miraOperations";
import * as v from "valibot";

import { MiraFailure } from "../data/context";
import { saveMiraFile } from "../data/files";
import type { MiraToolContext, MiraToolDefinition } from "../executor/toolDefinition";
import {
    sandboxFileEditSchema,
    sandboxPathSchema,
    sandboxSpliceFileLimit,
} from "../sandbox/edits";
import program from "./workspace.py" with { type: "text" };

const digest = v.pipe(v.string(), v.regex(/^[a-f0-9]{64}$/));
const fileLimit = 262_144;
const count = v.nullable(v.pipe(v.number(), v.integer(), v.minValue(0)));
const receipt = v.object({
    sha256: v.nullable(digest),
    changed: v.optional(v.boolean()),
    deleted: v.optional(v.boolean()),
    change: v.optional(
        v.object({
            additions: count,
            deletions: count,
            patch: v.nullable(v.pipe(v.string(), v.maxLength(24_000))),
        })
    ),
});
const assignment = v.strictObject({
    childThreadId: v.pipe(v.string(), v.uuid()),
    checkout: v.pipe(v.string(), v.maxLength(1024), v.regex(/^\/[^\r\n\0]+$/)),
    paths: v.pipe(v.array(sandboxPathSchema), v.minLength(1), v.maxLength(100)),
});
const read = v.strictObject({
    path: v.optional(sandboxPathSchema),
    search: v.optional(v.pipe(v.string(), v.maxLength(240))),
    offset: v.optional(
        v.pipe(
            v.number(),
            v.integer(),
            v.minValue(0),
            v.maxValue(sandboxSpliceFileLimit)
        ),
        0
    ),
});
const filePath = {
    type: "string",
    description: "An exact assigned repository-relative path.",
};
const commit = v.pipe(v.string(), v.regex(/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/));
const identitySchema = v.object({
    identity: v.tuple([v.string(), v.string(), v.string(), commit]),
});
type Identity = v.InferOutput<typeof identitySchema>["identity"];
type Dispatch = (
    input: MiraHostCommand,
    signal: AbortSignal,
    epoch?: string | null
) => Promise<{ stdout: string; truncated: boolean }>;
type Grant = {
    checkout: string;
    paths: Set<string>;
    identity: Identity;
    epoch: string | null;
};

/** Expose per-child source assignments only inside one owner-initiated chat turn.
 * @param dispatch - The existing leased, cancellable main-host transport.
 * @param access - Reads and rechecks the operator's current permission epoch.
 * @param filesDirectory - Private attachment storage for bounded patches from verified edits.
 * @returns Parent assignment and child file tools backed by the same development checkout.
 */
export function createWorkspaceTools(
    dispatch: Dispatch,
    access: (signal: AbortSignal, epoch?: string | null) => Promise<string | null>,
    filesDirectory?: string
): MiraToolDefinition[] {
    const grants = new Map<string, Grant>();
    const invoke = async (request: object, epoch: string | null, signal: AbortSignal) => {
        const command =
            "exec /usr/bin/python3 -I -c '" +
            program.replaceAll("'", String.raw`'\''`) +
            "' <<'MIRA_WORKSPACE_INPUT'\n" +
            JSON.stringify(request) +
            "\nMIRA_WORKSPACE_INPUT";
        const result = await dispatch(
            {
                target: "main",
                command,
                reason: "Work on assigned development files.",
                timeoutSeconds: 30,
            },
            signal,
            epoch
        );
        if (result.truncated) throw new Error("Workspace result was truncated.");
        const data: unknown = JSON.parse(result.stdout);
        if (
            data &&
            typeof data === "object" &&
            "error" in data &&
            typeof data.error === "string"
        )
            throw new MiraFailure("CONFLICT", data.error);
        return data;
    };
    const grantFor = (context: MiraToolContext, writablePath?: string) => {
        const grant = context.childThreadId && grants.get(context.childThreadId);
        if (!grant || (writablePath && !grant.paths.has(writablePath)))
            throw new MiraFailure(
                "FORBIDDEN",
                "Ask the parent to assign this file to your thread."
            );
        return grant;
    };
    return [
        {
            name: "mira_workspace_assign",
            automatic: false,
            description:
                "Assign exact source paths in an existing development Git checkout on main to one spawned child thread for this chat run. Spawn the worker first, use its verified thread ID here, then message it the paths. Additional assignments extend the same checkout. The child edits the shared working tree, so you can inspect and integrate its diff directly.",
            inputSchema: {
                type: "object",
                additionalProperties: false,
                required: ["childThreadId", "checkout", "paths"],
                properties: {
                    childThreadId: { type: "string", format: "uuid" },
                    checkout: {
                        type: "string",
                        description:
                            "Canonical absolute root of the task worktree on main.",
                    },
                    paths: { type: "array", items: filePath, minItems: 1, maxItems: 100 },
                },
            },
            action: async (input, signal, context) => {
                if (context.childThreadId)
                    throw new MiraFailure(
                        "FORBIDDEN",
                        "Only the parent may assign files."
                    );
                const value = v.parse(assignment, input);
                const epoch = await access(signal);
                const { identity } = v.parse(
                    identitySchema,
                    await invoke(
                        { checkout: value.checkout, operation: "assign" },
                        epoch,
                        signal
                    )
                );
                const previous = grants.get(value.childThreadId);
                if (
                    previous &&
                    (previous.checkout !== value.checkout ||
                        previous.epoch !== epoch ||
                        previous.identity.some((part, index) => part !== identity[index]))
                )
                    throw new MiraFailure(
                        "CONFLICT",
                        "Assign a new worker to the changed checkout or permission scope."
                    );
                const paths = new Set([...(previous?.paths ?? []), ...value.paths]);
                if (paths.size > 100)
                    throw new MiraFailure(
                        "CONFLICT",
                        "A child assignment supports up to 100 files."
                    );
                grants.set(value.childThreadId, {
                    epoch,
                    identity,
                    checkout: value.checkout,
                    paths,
                });
                return {
                    childThreadId: value.childThreadId,
                    paths: [...paths],
                    branch: identity[2] || null,
                    commit: identity[3],
                };
            },
        },
        {
            name: "mira_workspace_read",
            automatic: false,
            readOnly: true,
            description:
                "Call with {} for your child thread ID and assigned paths. With search, list tracked paths. With path, read a tracked or assigned UTF-8 file up to 16 MiB. For more content pass nextOffset as offset (Unicode code points). Each slice also reports its spliceOffset in UTF-16 units and the SHA-256 of the complete original for mira_workspace_edit.",
            inputSchema: {
                type: "object",
                additionalProperties: false,
                properties: {
                    path: filePath,
                    search: { type: "string", maxLength: 240 },
                    offset: { type: "integer", minimum: 0 },
                },
            },
            action: async (input, signal, context) => {
                const value = v.parse(read, input);
                if (value.path && value.search !== undefined)
                    throw new MiraFailure("CONFLICT", "Choose a file path or a search.");
                if (!value.path && value.search === undefined) {
                    if (!context.childThreadId)
                        throw new MiraFailure(
                            "FORBIDDEN",
                            "Only a subagent owns a file assignment."
                        );
                    await access(signal);
                    return {
                        childThreadId: context.childThreadId,
                        paths: [...(grants.get(context.childThreadId)?.paths ?? [])],
                    };
                }
                const grant = grantFor(context);
                return invoke(
                    {
                        ...value,
                        checkout: grant.checkout,
                        identity: grant.identity,
                        operation: value.path ? "read" : "list",
                        trackedOnly: !!value.path && !grant.paths.has(value.path),
                    },
                    grant.epoch,
                    signal
                );
            },
        },
        {
            name: "mira_workspace_edit",
            automatic: false,
            commitsIndependently: true,
            description:
                "Edit one assigned file in the shared working tree using its full beforeSha256. Supply either complete content (up to 256 KiB) or sorted, non-overlapping splices for targeted changes in UTF-8 files up to 16 MiB. Each splice uses a zero-based start and deleteCount in UTF-16 units of the original file, plus insert text. Use spliceOffset from mira_workspace_read to locate a slice, not its code-point nextOffset. Use a null hash to create and null content to delete. Read again if the fingerprint has changed.",
            inputSchema: {
                type: "object",
                additionalProperties: false,
                required: ["path", "beforeSha256"],
                oneOf: [{ required: ["content"] }, { required: ["splices"] }],
                properties: {
                    path: filePath,
                    content: { type: ["string", "null"], maxLength: fileLimit },
                    splices: {
                        type: "array",
                        minItems: 1,
                        maxItems: 4096,
                        items: {
                            type: "object",
                            additionalProperties: false,
                            required: ["start", "deleteCount", "insert"],
                            properties: {
                                start: { type: "integer", minimum: 0 },
                                deleteCount: { type: "integer", minimum: 0 },
                                insert: { type: "string" },
                            },
                        },
                    },
                    beforeSha256: { type: ["string", "null"], pattern: "^[a-f0-9]{64}$" },
                },
            },
            action: async (input, signal, context) => {
                const value = v.parse(sandboxFileEditSchema, input);
                const grant = grantFor(context, value.path);
                if (Buffer.byteLength(JSON.stringify(value)) > 1_048_576)
                    throw new MiraFailure(
                        "BAD_REQUEST",
                        "A workspace edit request must fit in one MiB."
                    );
                const { change, ...result } = v.parse(
                    receipt,
                    await invoke(
                        {
                            ...value,
                            checkout: grant.checkout,
                            identity: grant.identity,
                            operation: "edit",
                        },
                        grant.epoch,
                        signal
                    )
                );
                if (!change) return result;
                const writeOperation = value.beforeSha256 === null ? "added" : "modified";
                const record: MiraChatFileChange = {
                    path: value.path,
                    operation:
                        "content" in value && value.content === null
                            ? "deleted"
                            : writeOperation,
                    additions: change.additions,
                    deletions: change.deletions,
                };
                const runId = context.run!.id;
                await context.client`UPDATE mira_tool_receipts SET file_change=${JSON.stringify(record)}::text::jsonb
                    WHERE id=${context.receiptId} AND run_id=${runId} AND state='running'`;
                if (change.patch && filesDirectory) {
                    try {
                        await saveMiraFile(
                            context,
                            filesDirectory,
                            {
                                id: Bun.randomUUIDv7(),
                                name:
                                    (value.path.split("/").at(-1) ?? "changes").slice(
                                        0,
                                        195
                                    ) + ".diff",
                                bytes: Buffer.from(change.patch),
                                work: { runId },
                            },
                            async (query, file) => {
                                const [linked] = await query<
                                    { id: string }[]
                                >`UPDATE mira_tool_receipts SET file_change=${JSON.stringify({ ...record, patchId: file.id })}::text::jsonb
                                WHERE id=${context.receiptId} AND run_id=${runId} AND state='running' RETURNING id`;
                                if (!linked)
                                    throw new Error(
                                        "The file change is no longer active."
                                    );
                            }
                        );
                    } catch {
                        // Attachment capacity or storage cannot undo the verified edit.
                    }
                }
                return result;
            },
        },
    ];
}
