import * as v from "valibot";

import policy from "./miraImprovementPolicy.json";
import { idSchema } from "./operations";

export const miraImprovementPolicy = Object.freeze(policy);
export const miraImprovementGrantSchema = v.strictObject({
    automationId: idSchema,
    automationVersion: v.pipe(v.number(), v.integer(), v.minValue(1)),
    version: v.pipe(v.number(), v.integer(), v.minValue(0)),
    enabled: v.boolean(),
    policyVersion: v.literal(miraImprovementPolicy.version),
});
export interface MiraImprovementGrant {
    automationId: string;
    version: number;
    enabled: boolean;
    current: boolean;
    available: boolean;
    blocked: { id: string; canClose: boolean; reason: string } | null;
}

export const miraImprovementResolveSchema = v.strictObject({
    id: idSchema,
    reviewed: v.literal(true),
    reason: v.pipe(v.string(), v.trim(), v.minLength(10), v.maxLength(2000)),
});
