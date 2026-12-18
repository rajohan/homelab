import { calendarFields } from "@homelab/contracts/generated/tools";
import type { CalendarEvent } from "@homelab/contracts/miraCalendar";

import { resourceLabel } from "../operations/resourceLabel";

type Scope = NonNullable<CalendarEvent["maintenance"]>;
type Services = "all" | { only: string[] };

// Empty selections are useful while editing, but never mean all services.
export interface MaintenanceDraft {
    targets: { host: string; services: Services }[];
    deferRules: string[];
}

const limits = calendarFields.maintenance.properties;
const namesLimit =
    limits.targets.items.properties.services.oneOf[1].properties.only.maxItems;

/** Require explicit targets and a nonempty selection on each restricted host.
 * @param draft - A local editor selection, possibly incomplete.
 * @returns Whether the selected targets can be submitted as a calendar scope.
 */
export function completeScope(draft: MaintenanceDraft): draft is Scope {
    return (
        draft.targets.length > 0 &&
        draft.targets.length <= limits.targets.maxItems &&
        draft.deferRules.length <= limits.deferRules.maxItems &&
        draft.targets.every(
            ({ services }) =>
                services === "all" ||
                (services.only.length > 0 && services.only.length <= namesLimit)
        )
    );
}

/** Allow a live window to release some of its targets without extending the deferral.
 * @param saved - Original version of the calendar entry.
 * @param draft - Unsaved targets and rule names.
 * @returns Whether every deferred incident would also fall under the original scope.
 */
export function coversScope(saved: Scope, draft: MaintenanceDraft) {
    if (draft.deferRules.some((name) => !saved.deferRules.includes(name))) return false;
    const original = new Map(saved.targets.map(({ host, services }) => [host, services]));
    return draft.targets.every(({ host, services }) => {
        const prior = original.get(host);
        if (prior === "all") return true;
        return (
            !!prior &&
            services !== "all" &&
            services.only.every((name) => prior.only.includes(name))
        );
    });
}

/** Keep a bounded summary in the agenda and maintenance list. The editor shows the full scope.
 * @param scope - A saved appointment with at least one host.
 * @returns Host names and the service selection for a single host, or a compact host list.
 */
export function maintenanceSummary({ targets }: Scope) {
    const [first, ...others] = targets;
    if (others.length > 0) {
        const names = targets.slice(0, 3).map(({ host }) => resourceLabel(host));
        return names.join(", ") + (targets.length > 3 ? ` +${targets.length - 3}` : "");
    }
    return maintenanceTarget(first);
}

/** Describe one host and the services covered on it.
 * @param target - A validated host selection.
 * @returns A compact label with up to two service names.
 */
export function maintenanceTarget({ host, services }: Scope["targets"][number]) {
    let selection = "All services";
    if (services !== "all") {
        selection =
            services.only.length > 2
                ? `${services.only.length} services`
                : services.only.map((name) => resourceLabel(name)).join(", ");
    }
    return resourceLabel(host) + " · " + selection;
}
