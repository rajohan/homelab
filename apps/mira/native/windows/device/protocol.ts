import * as v from "valibot";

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
