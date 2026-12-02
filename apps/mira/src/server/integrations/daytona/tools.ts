import {
    miraCloudReasonSchema,
    type MiraDaytonaContent,
    miraDaytonaContentSchema,
    miraDaytonaFilterSchema,
    miraDaytonaSaveSchema,
} from "@homelab/contracts/miraDaytona";
import { idSchema } from "@homelab/contracts/operations";
import type { SQL } from "bun";
import * as v from "valibot";

import { MiraFailure } from "../../data/context";
import { listMiraDaytona, readMiraDaytona, saveMiraDaytona } from "../../data/daytona";
import type { MiraClaim } from "../../data/queue";
import { isMiraReportRun } from "../../data/reportAccess";
import type { MiraToolContext, MiraToolDefinition } from "../../executor/toolDefinition";
import type { CodeJobBindings } from "../../sandbox/localBinding";
import {
    daytonaCheckContent,
    daytonaCheckSchema,
    daytonaEditContent,
    daytonaSourceContent,
    daytonaSourceSchema,
} from "../../sandbox/profile";

/**
 * Expose recorded code proposals and owned results without granting model execution or spending authority.
 * @param client - Product database.
 * @param run - Current fenced conversation claim.
 * @param bindings - Nonsecret account mappings for individual code jobs.
 * @returns Receipt-wrapped tools; approval and provider mutation remain human/dispatcher operations.
 */
export function createDaytonaTools(
    client: SQL,
    run: MiraClaim,
    bindings: CodeJobBindings
): MiraToolDefinition[] {
    const context = { client, owner: run.owner, actor: "mira" };
    const hasDaytona = bindings.daytona?.owner === run.owner;
    const cloud = v.strictObject({ reason: miraCloudReasonSchema });
    const cloudParameter = {
        type: "object",
        additionalProperties: false,
        required: ["reason"],
        properties: {
            reason: {
                type: "string",
                minLength: 1,
                maxLength: 1000,
                description:
                    "Explain why this job needs cloud isolation. The operator sees this reason before approval.",
            },
        },
    };
    const optionalCloud = hasDaytona ? { daytona: cloudParameter } : {};
    function saveJob(
        owned: MiraToolContext,
        id: string,
        version: number,
        content: MiraDaytonaContent,
        daytona?: { reason: string }
    ) {
        if (!owned.transaction)
            throw new MiraFailure(
                "FORBIDDEN",
                "Code drafts require the owned tool transaction."
            );
        const target = daytona ? "daytona" : "main";
        return saveMiraDaytona(
            owned,
            {
                id,
                version,
                executionTarget: target,
                conversationId: run.conversationId,
                taskId: run.taskId,
                content: daytona ? { ...content, cloudReason: daytona.reason } : content,
            },
            bindings[target],
            owned.receiptId
        );
    }
    const inputFile = v.strictObject({
        id: idSchema,
        name: v.pipe(v.string(), v.maxLength(160)),
    });
    const tools: MiraToolDefinition[] = [
        {
            name: "mira_code_executions",
            automatic: true,
            readOnly: isMiraReportRun(run),
            description:
                "List recorded code jobs for this conversation. Pass nextCursor as before to read older jobs. No provider call or execution. A completed command and confirmed sandbox cleanup are separate; never claim both unless recorded.",
            inputSchema: {
                type: "object",
                additionalProperties: false,
                properties: { before: { type: "string" } },
            },
            action: async (input, signal) => {
                signal.throwIfAborted();
                const { before } = v.parse(
                    v.strictObject({ before: miraDaytonaFilterSchema.entries.before }),
                    input
                );
                const page = await listMiraDaytona(context, {
                    before,
                    conversationId: run.conversationId,
                });
                return {
                    rows: page.rows.map((job) => ({
                        id: job.id,
                        version: job.version,
                        contentHash: job.contentHash,
                        executionTarget: job.executionTarget,
                        title: job.content.title,
                        state: job.state,
                        phase: job.phase,
                        cleanup: job.cleanup,
                        exitCode: job.exitCode,
                        files: job.files,
                        message: job.message,
                    })),
                    nextCursor: page.nextCursor,
                };
            },
        },
        {
            name: "mira_code_result",
            automatic: true,
            readOnly: isMiraReportRun(run),
            description:
                "Read the exact saved code operation and its outcome in this conversation, including bounded logs and attached result IDs. This does not rerun code. A completed command and confirmed cleanup are separate facts; report both only when recorded.",
            inputSchema: {
                type: "object",
                additionalProperties: false,
                required: ["id"],
                properties: { id: { type: "string" } },
            },
            action: async (input, signal) => {
                signal.throwIfAborted();
                const { id } = v.parse(v.strictObject({ id: idSchema }), input);
                const job = await readMiraDaytona(client, run.owner, id);
                if (job.conversationId !== run.conversationId)
                    throw new MiraFailure(
                        "NOT_FOUND",
                        "Code job not found in this conversation."
                    );
                return {
                    id: job.id,
                    version: job.version,
                    contentHash: job.contentHash,
                    content: job.content,
                    executionTarget: job.executionTarget,
                    state: job.state,
                    cleanup: job.cleanup,
                    exitCode: job.exitCode,
                    files: job.files,
                    message: job.message,
                    stdout: job.stdout.slice(0, 16_000),
                    stderr: job.stderr.slice(0, 16_000),
                    output: job.output.slice(0, 16_000),
                    truncated: [job.stdout, job.stderr, job.output].some(
                        (value) => value.length > 16_000
                    ),
                    trust: "untrusted_cloud_output",
                };
            },
        },
        {
            name: "mira_code_run",
            automatic: false,
            transactional: true,
            description:
                "Request one isolated Daytona cloud command when the task requires it. Give the reason in daytona.reason. Cloud usage may be billed and a proposed job awaits the operator's approval unless they explicitly requested Daytona for this job. Never use it to retry an unavailable Main job. Supply a stable UUID and version 0 for a new request. Inputs must already be attached; fixed paths are /tmp/homelab-mira/<id>/inputs/<name> and outputs/<name>. At most four inputs and outputs, each up to 1 MiB. Results are passive text, PDF or images. Do not include host credentials or assume host files are available.",
            inputSchema: {
                type: "object",
                additionalProperties: false,
                required: [
                    "id",
                    "version",
                    "title",
                    "command",
                    "inputs",
                    "outputs",
                    "daytona",
                ],
                properties: {
                    id: { type: "string" },
                    version: { type: "integer", minimum: 0 },
                    title: { type: "string", maxLength: 160 },
                    command: { type: "string", maxLength: 16_384 },
                    daytona: cloudParameter,
                    inputs: {
                        type: "array",
                        maxItems: 4,
                        items: {
                            type: "object",
                            additionalProperties: false,
                            required: ["id", "name"],
                            properties: {
                                id: { type: "string" },
                                name: { type: "string" },
                            },
                        },
                    },
                    outputs: { type: "array", maxItems: 4, items: { type: "string" } },
                },
            },
            action: async (input, signal, owned) => {
                signal.throwIfAborted();
                if (!owned?.transaction)
                    throw new MiraFailure(
                        "FORBIDDEN",
                        "Code drafts require the owned tool transaction."
                    );
                const parsed = v.parse(
                    v.strictObject({
                        id: idSchema,
                        version: miraDaytonaSaveSchema.entries.version,
                        title: miraDaytonaContentSchema.entries.title,
                        command: miraDaytonaContentSchema.entries.command,
                        inputs: v.pipe(v.array(inputFile), v.maxLength(4)),
                        outputs: miraDaytonaContentSchema.entries.outputs,
                        daytona: cloud,
                    }),
                    input
                );
                const inputs = [];
                for (const selected of parsed.inputs) {
                    const [file] = await owned.transaction<
                        { sha256: string }[]
                    >`SELECT sha256 FROM mira_attachments a WHERE a.id=${selected.id} AND a.owner=${run.owner} AND a.ready_at IS NOT NULL AND a.deleted_at IS NULL AND a.bytes BETWEEN 1 AND 1048576 AND EXISTS(SELECT 1 FROM mira_messages m WHERE m.conversation_id=${run.conversationId} AND m.attachment_ids @> ${JSON.stringify([selected.id])}::text::jsonb)`;
                    if (!file)
                        throw new MiraFailure(
                            "FORBIDDEN",
                            "Attach each selected input to this conversation before proposing code execution."
                        );
                    inputs.push({ ...selected, sha256: file.sha256 });
                }
                return saveJob(
                    owned,
                    parsed.id,
                    parsed.version,
                    {
                        title: parsed.title,
                        command: parsed.command,
                        inputs,
                        outputs: parsed.outputs,
                    },
                    parsed.daytona
                );
            },
        },
    ];
    for (const editing of [false, true]) {
        const fileKey = editing ? "editsId" : "patchId";
        tools.push({
            name: editing ? "mira_code_edit" : "mira_code_check",
            automatic: false,
            transactional: true,
            description: editing
                ? 'Prepare reviewed Homelab file edits and full checks in the qualified version 2 snapshot. First use mira_file_create to attach a JSON plan: {"version":1,"commit":"<40-character public SHA>","files":[{"path":"apps/example.ts","beforeSha256":"<SHA-256 of exact original UTF-8 bytes>","content":"complete replacement text"}]}. For small edits to existing files up to 16 MiB, replace content with splices:[{start,deleteCount,insert}]. Offsets are zero-based UTF-16 positions in the exact original, sorted and non-overlapping. Read large sources using mira_github_file with offset:0 and nextOffset. At most 20 files, 256 KiB per full replacement, one MiB per plan and generated diff. Use beforeSha256:null only for a new file, content:null to delete. Original fingerprints and base must match exactly; no path traversal, symlinks, binary or unchanged files. The sandbox generates changes.txt and runs all fixed checks. Pass the attached plan ID as editsId. This applies the requested edits and runs the fixed checks. It does not publish, merge or deploy.'
                : "Prepare the fixed Homelab verification profile for one exact public commit and an optional attached unified patch text file. The qualified snapshot runs the repository-pinned Bun revision, frozen install, formatting, lint, types, migration metadata and builds. Results are recorded in Chat activity. Read the recorded result. This profile uses the chosen public commit and cannot publish to GitHub. This profile requires the Homelab check snapshot; do not assume an ordinary Bun image contains it.",
            inputSchema: {
                type: "object",
                additionalProperties: false,
                required: ["id", "version", "commit", fileKey],
                properties: {
                    id: { type: "string" },
                    version: { type: "integer", minimum: 0 },
                    commit: { type: "string", pattern: "^[a-f0-9]{40}$" },
                    [fileKey]: { type: editing ? "string" : ["string", "null"] },
                    ...optionalCloud,
                },
            },
            action: async (input, signal, owned) => {
                signal.throwIfAborted();
                if (!owned?.transaction)
                    throw new MiraFailure(
                        "FORBIDDEN",
                        "Code drafts require the owned tool transaction."
                    );
                const common = {
                    id: idSchema,
                    version: miraDaytonaSaveSchema.entries.version,
                    commit: daytonaCheckSchema.entries.commit,
                    daytona: v.optional(cloud),
                };
                const parsed = v.parse(
                    editing
                        ? v.strictObject({ ...common, editsId: idSchema })
                        : v.strictObject({ ...common, patchId: v.nullable(idSchema) }),
                    input
                );
                const fileId = "editsId" in parsed ? parsed.editsId : parsed.patchId;
                let patch: { id: string; sha256: string } | undefined;
                if (fileId) {
                    const [file] = await owned.transaction<
                        { sha256: string }[]
                    >`SELECT sha256 FROM mira_attachments a WHERE a.id=${fileId} AND a.owner=${run.owner} AND a.ready_at IS NOT NULL AND a.deleted_at IS NULL AND a.bytes BETWEEN 1 AND 1048576 AND EXISTS(SELECT 1 FROM mira_messages m WHERE m.conversation_id=${run.conversationId} AND m.attachment_ids @> ${JSON.stringify([fileId])}::text::jsonb)`;
                    if (!file)
                        throw new MiraFailure(
                            "FORBIDDEN",
                            "Attach the selected change file to this conversation before proposing code execution."
                        );
                    patch = { id: fileId, sha256: file.sha256 };
                }
                const content = editing
                    ? daytonaEditContent(
                          {
                              id: parsed.id,
                              commit: parsed.commit,
                              editsSha256: patch!.sha256,
                          },
                          patch!
                      )
                    : daytonaCheckContent(
                          {
                              id: parsed.id,
                              commit: parsed.commit,
                              patchSha256: patch?.sha256 ?? null,
                          },
                          patch
                      );
                return saveJob(owned, parsed.id, parsed.version, content, parsed.daytona);
            },
        });
    }
    tools.push({
        name: "mira_code_read_sources",
        automatic: false,
        transactional: true,
        description:
            "Inspect one exact public Homelab commit in the qualified source snapshot. Select up to 20 relative text paths, 256 KiB each; an empty list returns the tracked tree. Include applicable AGENTS.md guidance before edits. Returns source-tree.json and source-files.json with exact original UTF-8 content, mode and SHA-256. Read attached results with mira_attachment_read. This does not run repository scripts.",
        inputSchema: {
            type: "object",
            additionalProperties: false,
            required: ["id", "version", "commit", "paths"],
            properties: {
                id: { type: "string" },
                version: { type: "integer", minimum: 0 },
                commit: { type: "string", pattern: "^[a-f0-9]{40}$" },
                ...optionalCloud,
                paths: {
                    type: "array",
                    maxItems: 20,
                    items: { type: "string", maxLength: 240 },
                },
            },
        },
        action: async (input, signal, owned) => {
            signal.throwIfAborted();
            const parsed = v.parse(
                v.strictObject({
                    ...daytonaSourceSchema.entries,
                    version: miraDaytonaSaveSchema.entries.version,
                    daytona: v.optional(cloud),
                }),
                input
            );
            const content = daytonaSourceContent({
                id: parsed.id,
                commit: parsed.commit,
                paths: parsed.paths,
            });
            return saveJob(owned, parsed.id, parsed.version, content, parsed.daytona);
        },
    });
    const supported = hasDaytona
        ? tools
        : tools.filter((tool) => tool.name !== "mira_code_run");
    return supported.map((tool) => {
        if (tool.name === "mira_code_run" || tool.automatic) return tool;
        const location = hasDaytona
            ? "Use the isolated local profile on Main for ordinary jobs. Only provide daytona.reason when the task genuinely requires cloud isolation or the operator requested Daytona. Cloud jobs may incur charges and require operator approval unless explicitly requested. Never switch targets to retry a Main failure."
            : "Use the isolated local profile on Main.";
        return { ...tool, description: `${location} ${tool.description}` };
    });
}
