import { miraModelSchema } from "@homelab/contracts/mira";
import * as v from "valibot";

import { environmentBindingSchema } from "./nativeEnvironment";
import type { ProviderFailure } from "./providerFailure";
import type { RuntimeToolResult } from "./toolResult";

/** Bound retained call identities without cutting normal interactive work off after a few clicks. */
export const runtimeToolCallLimit = 16_384;

const id = v.union([v.string(), v.pipe(v.number(), v.integer())]);
export const envelopeSchema = v.union([
    v.object({ id, method: v.string(), params: v.optional(v.unknown()) }),
    v.object({ method: v.string(), params: v.optional(v.unknown()) }),
    v.object({ id, error: v.object({ code: v.number(), message: v.string() }) }),
    v.object({ id, result: v.unknown() }),
]);
export type RpcId = v.InferOutput<typeof id>;
export interface RuntimeEvent {
    method: string;
    params: unknown;
}
export const accountSchema = v.object({
    account: v.nullable(v.object({ type: v.string(), planType: v.optional(v.string()) })),
});
// Provider catalogs may advertise modalities that Mira's text/image transport does not use.
const runtimeModelSchema = v.object({
    ...miraModelSchema.entries,
    inputModalities: v.optional(
        v.pipe(
            v.array(v.string()),
            v.transform((modalities) =>
                modalities.filter(
                    (modality) => modality === "text" || modality === "image"
                )
            )
        ),
        ["text", "image"]
    ),
});
export const modelsSchema = v.object({
    data: v.pipe(v.array(runtimeModelSchema), v.maxLength(100)),
    nextCursor: v.nullable(v.string()),
});
export const initializeSchema = v.object({ codexHome: v.string() });
export const threadSchema = v.object({
    thread: v.object({ id: v.string(), environments: v.array(environmentBindingSchema) }),
    modelProvider: v.literal("openai"),
    cwd: v.string(),
    instructionSources: v.pipe(v.array(v.string()), v.maxLength(0)),
    approvalPolicy: v.literal("untrusted"),
    sandbox: v.object({
        type: v.literal("readOnly"),
        networkAccess: v.optional(v.literal(false), false),
    }),
});
// A running native child inherits the active turn's isolated external workspace.
// Ordinary threads and reviewers must still satisfy the stricter read-only schema.
export const nativeChildThreadSchema = v.object({
    ...threadSchema.entries,
    approvalPolicy: v.literal("never"),
    sandbox: v.object({
        type: v.literal("externalSandbox"),
        networkAccess: v.literal("restricted"),
    }),
});
export const turnSchema = v.object({ turn: v.object({ id: v.string() }) });
export const completedSchema = v.object({
    threadId: v.string(),
    turn: v.object({
        id: v.string(),
        status: v.picklist(["completed", "interrupted", "failed", "inProgress"]),
        error: v.optional(v.unknown()),
    }),
});
export const deltaSchema = v.object({
    threadId: v.string(),
    turnId: v.string(),
    itemId: v.string(),
    delta: v.string(),
});
export const toolCallSchema = v.object({
    threadId: v.string(),
    turnId: v.string(),
    callId: v.string(),
    tool: v.string(),
    arguments: v.unknown(),
});
export interface RuntimeTool<Result extends RuntimeToolResult = string> {
    name: string;
    readOnly?: boolean;
    description: string;
    inputSchema: Record<string, unknown>;
    execute: (
        input: unknown,
        signal: AbortSignal,
        call: { callId: string; threadId: string; turnId: string; reviewer?: boolean }
    ) => Promise<Result>;
}
/** Decide which registered host tools a verified child of the current chat may call.
 * @param tool - A service-defined tool from this run's filtered registry.
 * @returns True for reads and for the editor that checks the child's exact file assignment.
 */
export function canCallFromChild(tool: { name: string; readOnly?: boolean | undefined }) {
    return tool.readOnly === true || tool.name === "mira_workspace_edit";
}

export interface TurnResult {
    id: string;
    status: "completed" | "interrupted" | "failed";
    text: string;
    failure?: ProviderFailure;
    contextMaintenance?: boolean;
}
export type RuntimeInput =
    | { type: "text"; text: string; text_elements: [] }
    | { type: "localImage"; path: string };
