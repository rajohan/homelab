import { idSchema } from "@homelab/contracts/operations";
import * as v from "valibot";

export const restartLocation = v.pipe(
    v.object({
        restartBatch: v.optional(idSchema),
        source: v.optional(v.pipe(v.string(), v.nonEmpty(), v.maxLength(160))),
    }),
    v.check((target) => !target.source || !target.restartBatch)
);
