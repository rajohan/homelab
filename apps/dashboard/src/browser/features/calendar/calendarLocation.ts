import { idSchema } from "@homelab/contracts/operations";
import { isCalendarDay } from "@homelab/markdown/mentions";
import * as v from "valibot";

export const calendarLocation = v.object({
    event: v.optional(idSchema),
    day: v.optional(v.pipe(v.string(), v.check(isCalendarDay))),
});
