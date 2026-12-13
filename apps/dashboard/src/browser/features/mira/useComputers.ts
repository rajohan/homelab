import type { MiraComputerSummary } from "@homelab/contracts/miraComputers";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { useExpired } from "../operations/useExpired";

/**
 * Share the operator's PC inventory between Settings and the open Chat picker.
 * @param interval - Polling interval in milliseconds for the active view.
 * @returns The query and whether the last successful observation is still recent.
 */
export function useComputers(interval: number) {
    const query = useQuery({
        queryKey: ["operations", "mira", "computers"],
        queryFn: ({ signal }) => api.mira.computers.list.query(undefined, { signal }),
        refetchInterval: interval,
        retry: false,
    });
    const expired = useExpired(query.dataUpdatedAt + 2 * interval);
    return { query, fresh: query.isSuccess && !expired };
}

/**
 * Distinguish equally named PCs by their public pairing ID.
 * @param pc - Computer to identify.
 * @param computers - Inventory visible to this operator.
 * @returns The name, with an unambiguous suffix when needed.
 */
export function computerName(
    pc: MiraComputerSummary,
    computers: readonly MiraComputerSummary[]
) {
    const others = computers.filter(
        (other) => other.id !== pc.id && other.label === pc.label
    );
    if (others.length === 0) return pc.label;
    const suffix = pc.id.slice(-8);
    return `${pc.label} · ${others.some((other) => other.id.endsWith(suffix)) ? pc.id : suffix}`;
}
