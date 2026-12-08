import type { CollectedLogQuery } from "@homelab/contracts/logs";

import type { LogLocation } from "./logLocation";

const levels = {
    all: [],
    warnings: ["warn", "error", "fatal"],
    errors: ["error", "fatal"],
} as const;

/** Turn the page's address into the server's bounded log selection.
 * @param location - The validated Logs page location.
 * @param search - The search text, which may trail the address while typing.
 * @returns The selection without a cursor.
 */
export function logQueryInput(
    location: LogLocation,
    search: string
): Omit<CollectedLogQuery, "cursor" | "resultPage"> {
    return {
        hosts: location.host ? [location.host] : [],
        services: location.service ? [location.service] : [],
        levels: [...levels[location.severity ?? "all"]],
        range: location.range ?? "24h",
        search,
        ...(location.field && location.value
            ? { field: { name: location.field, value: location.value } }
            : {}),
    };
}
