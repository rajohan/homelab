import type { ScheduleSummary } from "@homelab/contracts/operations";

type Entry = {
    id: string;
    schedule: ScheduleSummary;
    owner?: ScheduleSummary | undefined;
    members?: number;
    nested?: boolean;
};

type Group = {
    id: "restart-checks";
    checks: number;
    services: number;
    disabled: number;
    nextRun: string | null;
    active: number;
};

const restart = ({ action }: ScheduleSummary) =>
    action.startsWith("maintenance.inspect.") || action.startsWith("updates.restart.");

/**
 * Keep every visible row in the same virtual list, including individual service controls.
 * @param ordered - Search matches in the operator's chosen sort order.
 * @param all - Complete registry for linking a service to a host outside the search.
 * @param expanded - Reveal the individual restart schedules.
 * @param host - Action whose shared services are expanded.
 * @param searching - Expose matches directly even if their parent is collapsed.
 * @returns Stable list keys and live counts, without manufacturing a runnable schedule.
 */
export function scheduleRows(
    ordered: readonly ScheduleSummary[],
    all: readonly ScheduleSummary[],
    expanded: boolean,
    host: string | undefined,
    searching: boolean
): (Group | Entry)[] {
    const registry = new Map(all.map((row) => [row.action, row]));
    const entry = (schedule: ScheduleSummary): Entry => ({
        id: schedule.id,
        schedule,
        owner: schedule.follows ? registry.get(schedule.follows) : undefined,
    });
    const checks = ordered.filter((row) => restart(row));
    if (searching || checks.length < 2) return ordered.map((row) => entry(row));
    const services = new Map<string, ScheduleSummary[]>();
    const independent = checks.filter((row) => {
        if (!row.follows || !registry.has(row.follows)) return true;
        const list = services.get(row.follows) ?? [];
        list.push(row);
        services.set(row.follows, list);
        return false;
    });
    const enabled = independent.filter((row) => row.enabled);
    let nextRun: string | null = null;
    for (const { nextRunAt } of enabled) {
        if (!nextRun || Date.parse(nextRunAt) < Date.parse(nextRun)) nextRun = nextRunAt;
    }
    const rows: (Group | Entry)[] = [];
    for (const row of ordered) {
        if (!restart(row)) {
            rows.push(entry(row));
            continue;
        }
        if (row !== independent[0]) continue;
        rows.push({
            id: "restart-checks",
            checks: independent.length,
            services: checks.length - independent.length,
            disabled: independent.length - enabled.length,
            active: independent.filter((item) => item.activeRun).length,
            nextRun,
        });
        if (!expanded) continue;
        for (const check of independent) {
            const members = services.get(check.action) ?? [];
            rows.push({ ...entry(check), nested: true, members: members.length });
            if (check.action === host) {
                for (const member of members)
                    rows.push({ ...entry(member), nested: true });
            }
        }
    }
    return rows;
}
