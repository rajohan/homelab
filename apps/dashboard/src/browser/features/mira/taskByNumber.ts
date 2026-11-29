import { queryOptions } from "@tanstack/react-query";
import * as v from "valibot";

import { api } from "../../api/client";

export const taskLocation = v.object({
    task: v.optional(
        v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(9_999_999_999))
    ),
});

/** Look up one owned task by its public number, independently of board filters and paging.
 * @param number - Task number as printed on its card.
 * @returns Shared query options for a board link and its hover preview.
 */
export function taskByNumber(number: number) {
    return queryOptions({
        queryKey: ["operations", "mira", "task-number", number],
        queryFn: async ({ signal }) => {
            const result = await api.mira.tasks.list.query(
                { search: "#" + number, archived: false },
                { signal }
            );
            return result.rows[0] ?? null;
        },
        staleTime: 15_000,
    });
}
