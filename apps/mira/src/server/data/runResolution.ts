import { type MiraRunResolution, miraRunResolveSchema } from "@homelab/contracts/mira";
import * as v from "valibot";

import { auditMira, type MiraContext, MiraFailure, type MiraQuery } from "./context";

/**
 * Identify terminal runs requiring operator follow-up, including uncertain tool effects.
 * @param query - Database connection used by the enclosing query with mira_runs aliased as r.
 * @returns A SQL predicate independent of any recorded follow-up decision.
 */
export function miraRunNeedsFollowup(query: MiraQuery) {
    return query`r.state NOT IN ('queued','running') AND (
        r.state IN ('failed','needs_attention') OR (r.state='interrupted' AND NOT r.cancel_requested)
        OR EXISTS(SELECT 1 FROM mira_tool_receipts t WHERE t.run_id=r.id AND t.state='unknown')
    )`;
}

/**
 * Close human follow-up without changing execution results or authorizing more work.
 * @param context - Authenticated operator; model tools cannot resolve their own outcomes.
 * @param input - Exact terminal run and operator's bounded explanation.
 * @returns The durable resolution; identical retries return the original receipt.
 */
export async function resolveMiraRun(
    context: MiraContext,
    input: v.InferOutput<typeof miraRunResolveSchema>
) {
    const checked = v.parse(miraRunResolveSchema, input);
    if (context.run)
        throw new MiraFailure("FORBIDDEN", "Only the operator can close follow-up.");
    return context.client.begin(async (query) => {
        const [run] = await query<
            { resolution: MiraRunResolution | null; eligible: boolean }[]
        >`SELECT followup_resolution AS resolution,(${miraRunNeedsFollowup(query)}) AS eligible FROM mira_runs r WHERE id=${checked.id} AND owner=${context.owner} FOR UPDATE`;
        if (!run) throw new MiraFailure("NOT_FOUND", "Run not found.");
        if (run.resolution) {
            if (
                run.resolution.outcome !== checked.outcome ||
                run.resolution.reason !== checked.reason
            )
                throw new MiraFailure(
                    "CONFLICT",
                    "Follow-up was already closed. Refresh to see the recorded decision."
                );
            return run.resolution;
        }
        if (!run.eligible)
            throw new MiraFailure(
                "PRECONDITION_FAILED",
                "This run has no terminal follow-up to close."
            );
        const resolution: MiraRunResolution = {
            outcome: checked.outcome,
            reason: checked.reason,
            closedAt: new Date().toISOString(),
            closedBy: context.actor,
        };
        await query`UPDATE mira_runs SET followup_resolution=${JSON.stringify(resolution)}::text::jsonb WHERE id=${checked.id} AND owner=${context.owner}`;
        await auditMira(query, context, "run.followup_closed", checked.id);
        return resolution;
    });
}
