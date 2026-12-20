import * as v from "valibot";

// Inventory identifiers are opaque and scoped to their resource kind.
const id = v.optional(v.pipe(v.string(), v.nonEmpty()));

export const automationLocation = v.object({
    trigger: v.optional(v.pipe(v.string(), v.maxLength(48))),
});
export const infrastructureLocation = v.pipe(
    v.object({ host: id, application: id, check: id, storage: id }),
    v.check((target) => Object.keys(target).length <= 1)
);
export const backupLocation = v.pipe(
    v.object({ backup: id, group: id, recovery: v.optional(v.literal(true)) }),
    v.check((target) => !target.backup || !target.group)
);

export type InventorySection = "hosts" | "services" | "applications";

/** Link a monitoring ID to its owning inventory, preserving the application directory namespace.
 * @param section - The inventory behind the reading.
 * @param identifier - The ID of one observation in that section.
 * @returns A typed search object for the same inspector used by a directory row.
 */
export function inventorySearch(section: InventorySection, identifier: string) {
    if (section === "applications") return { application: "metric:" + identifier };
    if (section === "services") return { check: identifier };
    return { host: identifier };
}
