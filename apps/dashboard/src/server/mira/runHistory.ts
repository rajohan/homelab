import type { miraRunListSchema, MiraRunSummary } from "@homelab/contracts/mira";
import type { MiraContext } from "@homelab/mira/data/context";
import { miraRunNeedsFollowup } from "@homelab/mira/data/runResolution";
import type * as v from "valibot";

import { sortedPage } from "../operations/sortedPage";

/**
 * Sort and filter all owned runs before taking a page.
 * @param context - Authenticated owner; deleted conversations retain their audit outcomes.
 * @param input - Validated sort boundary and optional unresolved-follow-up filter.
 * @returns Stable pages ordered across the complete matching history.
 */
export async function listMiraRunHistory(
    context: MiraContext,
    input: v.InferOutput<typeof miraRunListSchema>
) {
    const query = context.client;
    const page = await sortedPage<MiraRunSummary>(
        query,
        {
            columns: query`r.followup_resolution AS "followupResolution",r.id,r.conversation_id AS "conversationId",r.automation_id AS "automationId",r.task_id AS "taskId",r.state,r.cancel_requested AS "cancelRequested",r.message,r.created_at::text AS "createdAt",r.started_at::text AS "startedAt",r.finished_at::text AS "finishedAt",COALESCE(c.title,'Deleted conversation') AS title,a.title AS "automationName",c.id IS NOT NULL AS "conversationAvailable"`,
            fromWhere: query`FROM mira_runs r
            LEFT JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
            LEFT JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner AND a.deleted_at IS NULL
            WHERE r.owner=${context.owner}
              ${input.needsReview ? query`AND r.followup_resolution IS NULL AND (${miraRunNeedsFollowup(query)})` : query``}`,
            id: query`r.id`,
            fields: {
                conversation: {
                    key: query`lower(COALESCE(c.title,'Deleted conversation'))`,
                },
                state: { key: query`r.state` },
                time: { key: query`r.created_at`, type: "timestamp" },
            },
        },
        input.sort ?? { id: "time", direction: "descending" },
        input.sortCursor,
        30
    );
    return { rows: page.items, nextCursor: page.nextSortCursor };
}
