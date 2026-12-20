import type { api } from "../../api/client";

export type RestartPlan = Awaited<ReturnType<typeof api.maintenance.plans.query>>[number];
export type RequirementFilter =
    | "attention"
    | "all"
    | "hosts"
    | "services"
    | "required"
    | "managed"
    | "manual"
    | "reboots"
    | "unknown"
    | "not-required";
export type RestartLocationFilter = "all" | "dashboard" | "external";
export interface RestartGroup {
    readonly host: RestartPlan["host"];
    readonly plans: readonly RestartPlan[];
    readonly required: number;
}

/** Read the latest measured requirement for display, including an earlier report while a check is pending.
 * @param plan - The server-owned current observation and its last measured requirement.
 * @returns The display requirement. Admission always uses the current observation.
 */
export function reportedRestart(plan: RestartPlan): boolean | null {
    return plan.required ?? plan.lastReportedRequired ?? null;
}

/** Check for missing service identity, a missing host report or an unknown requirement.
 * @param plan - Latest target reading returned by the server.
 * @returns Whether the operator needs a new measurement for this target.
 */
export function incompleteRestart(plan: RestartPlan): boolean {
    return (
        !plan.observed ||
        (plan.kind === "host" && plan.fleetEvidence !== "measured") ||
        (plan.kind === "service" &&
            !plan.external &&
            !plan.allowed &&
            plan.active !== "inactive" &&
            plan.inspectTarget === plan.target) ||
        (plan.required === null && plan.active !== "inactive")
    );
}

/** Remove a redundant host prefix or suffix when the row already sits under its host.
 * @param plan - The target as labelled by the host or site catalogue.
 * @returns A display label without changing the unit or the restart target.
 */
export function restartLabel(plan: RestartPlan) {
    const prefix = plan.host.label + " · ";
    const suffix = " on " + plan.host.label;
    if (plan.label.startsWith(prefix)) return plan.label.slice(prefix.length);
    return plan.label.toLowerCase().endsWith(suffix.toLowerCase())
        ? plan.label.slice(0, -suffix.length)
        : plan.label;
}

/** Name the exact service and host at both selection and confirmation.
 * @param plan - The server's service or host plan.
 * @returns The service and host without repeating an existing location suffix.
 */
export function restartTargetName(plan: RestartPlan) {
    if (plan.kind === "host") return plan.host.label;
    return `${restartLabel(plan)} on ${plan.host.label}`;
}

/** Compare the reviewed fleet with the current server selection regardless of display order.
 * @param reviewed - Services frozen when confirmation opened.
 * @param eligible - Services currently eligible across all hosts, before filtering.
 * @returns True only for the same target IDs and observation revisions.
 */
export function sameRestartBatch(
    reviewed: readonly RestartPlan[],
    eligible: readonly RestartPlan[]
) {
    if (reviewed.length !== eligible.length) return false;
    const revisions = new Map(eligible.map(({ target, revision }) => [target, revision]));
    return reviewed.every(({ target, revision }) => revisions.get(target) === revision);
}

/** Describe pending fleet work independently of the operator's current list filters.
 * @param plans - Current plans from the configured hosts and their service reports.
 * @returns Required work by location, independent of the automatic restart policy.
 */
export function restartWorkload(plans: readonly RestartPlan[]) {
    const required = plans.filter((plan) => reportedRestart(plan) === true);
    const services = required.filter((plan) => plan.kind === "service");
    const dashboard = services.filter((plan) => !plan.external);
    const incomplete = plans.filter((plan) => incompleteRestart(plan));
    const incompleteHosts = new Map(
        incomplete.map((plan) => [plan.host.id, plan.host.label])
    );
    return {
        required,
        incomplete,
        dashboard,
        eligible: dashboard.filter((plan) => plan.required === true && plan.allowed),
        awaiting: dashboard.filter(
            (plan) => plan.required === null || (!plan.allowed && !plan.observed)
        ),
        external: services.filter((plan) => plan.external),
        unavailable: dashboard.filter(
            (plan) => plan.required === true && !plan.allowed && plan.observed
        ),
        reboots: required.filter((plan) => plan.kind === "host"),
        incompleteHosts: [...incompleteHosts.values()].toSorted((a, b) =>
            a.localeCompare(b)
        ),
    };
}

/** Group visible restart targets by host, preserving host actions and prioritising outstanding work.
 * @param plans - Fleet observations.
 * @param search - Case-insensitive terms matched against host, service label and unit name.
 * @param requirement - Current requirement filter.
 * @param location - Current restart location filter.
 * @returns Host groups with pending work first and host actions separated from service actions.
 */
export function restartGroups(
    plans: readonly RestartPlan[],
    search: string,
    requirement: RequirementFilter,
    location: RestartLocationFilter
): RestartGroup[] {
    const words = search.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const groups = new Map<
        string,
        { host: RestartPlan["host"]; plans: RestartPlan[]; required: number }
    >();
    for (const plan of plans) {
        const text = [
            plan.host.label,
            plan.kind === "host" ? "Host reboot" : plan.unit,
            plan.label,
        ]
            .join(" ")
            .toLowerCase();
        const unknown = incompleteRestart(plan);
        const reported = reportedRestart(plan);
        if (
            !words.every((word) => text.includes(word)) ||
            (requirement === "hosts" && plan.kind !== "host") ||
            (requirement === "services" && plan.kind !== "service") ||
            (requirement === "attention" && !reported && !unknown) ||
            (requirement === "required" && reported !== true) ||
            (requirement === "managed" &&
                (!reported || plan.kind !== "service" || plan.external)) ||
            (requirement === "manual" &&
                (!reported || plan.kind !== "service" || !plan.external)) ||
            (requirement === "reboots" && (!reported || plan.kind !== "host")) ||
            (requirement === "unknown" && !unknown) ||
            (requirement === "not-required" && (plan.required !== false || unknown)) ||
            (location === "external" && !plan.external) ||
            (location === "dashboard" && plan.external)
        )
            continue;
        const group = groups.get(plan.host.id) ?? {
            host: plan.host,
            plans: [],
            required: 0,
        };
        group.plans.push(plan);
        if (reported) group.required++;
        groups.set(plan.host.id, group);
    }
    return [...groups.values()]
        .map((group) => ({
            ...group,
            plans: group.plans.toSorted(
                (a, b) =>
                    Number(b.kind === "host") - Number(a.kind === "host") ||
                    Number(reportedRestart(b) === true) -
                        Number(reportedRestart(a) === true) ||
                    Number(incompleteRestart(b)) - Number(incompleteRestart(a)) ||
                    a.label.localeCompare(b.label) ||
                    a.target.localeCompare(b.target)
            ),
        }))
        .toSorted(
            (a, b) =>
                Number(b.required > 0) - Number(a.required > 0) ||
                a.host.label.localeCompare(b.host.label) ||
                a.host.id.localeCompare(b.host.id)
        );
}
