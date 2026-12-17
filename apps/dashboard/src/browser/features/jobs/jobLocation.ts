import { idSchema } from "@homelab/contracts/operations";
import * as v from "valibot";

export const jobLocation = v.object({
    run: v.optional(idSchema),
    agentRun: v.optional(idSchema),
    check: v.optional(idSchema),
    change: v.optional(idSchema),
    history: v.optional(v.picklist(["failures24h", "failures", "warnings", "code"])),
});
