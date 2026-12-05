import type { ToolContracts } from "./generated/tools";

export type PrepareSourceUpdates = ToolContracts["mira_source_prepare"]["input"];
type Pin = Exclude<PrepareSourceUpdates, { all: unknown }>;
type Snapshot = NonNullable<
    ToolContracts["ops_releases_dependencies"]["unpagedOutput"]["snapshot"]
>;
export type AvailableSourceUpdate = Pin &
    Pick<Snapshot["value"]["items"][number], "name">;

/** Collect updates confirmed by the upstream checks.
 * @param items - Dependency observations from the current manifest.
 * @returns Available updates with their installed and proposed versions.
 */
export function availableSourceUpdates(
    items: Readonly<Snapshot["value"]["items"]>
): AvailableSourceUpdate[] {
    return items.flatMap((item) =>
        item.status === "available" && item.available
            ? [
                  {
                      dependency: item.id,
                      name: item.name,
                      pinned: item.pinned,
                      available: item.available,
                  },
              ]
            : []
    );
}

/** Match a reviewed single update or complete batch against the current offered updates.
 * @param input - Versions displayed at confirmation.
 * @param available - Fresh updates in the operator's current source inventory.
 * @returns Server-observed rows, or null if the selection is incomplete or changed.
 */
export function matchSourceUpdates(
    input: PrepareSourceUpdates,
    available: readonly AvailableSourceUpdate[]
) {
    const expected = "all" in input ? input.all : [input];
    if ("all" in input && expected.length !== available.length) return null;
    const reviewed = new Map(expected.map((row) => [row.dependency, row]));
    const matching = available.filter((row) => {
        const before = reviewed.get(row.dependency);
        return before?.pinned === row.pinned && before.available === row.available;
    });
    return matching.length === expected.length ? matching : null;
}
