import * as v from "valibot";

export const knowledgeLocation = v.object({
    manual: v.optional(v.pipe(v.string(), v.regex(/^[a-z][a-z0-9-]{0,79}$/u))),
    page: v.optional(v.pipe(v.string(), v.uuid())),
    section: v.optional(v.pipe(v.string(), v.maxLength(350))),
    line: v.optional(v.pipe(v.number(), v.integer(), v.minValue(1))),
    atVersion: v.optional(v.pipe(v.number(), v.integer(), v.minValue(1))),
    history: v.optional(v.literal(true)),
    archived: v.optional(v.literal(true)),
});
