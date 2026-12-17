import type { MiraRunSummary } from "@homelab/contracts/mira";
import { Badge } from "@homelab/ui";

import { reportOutcomes } from "./reportOutcomes";
import { miraStatusTone } from "./statusTone";

/** Report a pending stop only until the worker records the final outcome.
 * @returns The shared status badge for Overview, history and run details.
 */
export function AgentRunStatus({
    run,
}: {
    readonly run: Pick<MiraRunSummary, "state" | "cancelRequested">;
}) {
    const stopping =
        run.cancelRequested && (run.state === "queued" || run.state === "running");
    return (
        <Badge tone={miraStatusTone(run.state)}>
            {run.state === "running" && !stopping && (
                <span aria-hidden="true" className="agent-signal">
                    <i />
                    <i />
                    <i />
                    <i />
                </span>
            )}
            <span>{stopping ? "Stopping" : reportOutcomes[run.state]}</span>
        </Badge>
    );
}
