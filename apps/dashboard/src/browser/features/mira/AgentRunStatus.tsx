import type { MiraRunSummary } from "@homelab/contracts/mira";
import { Badge } from "@homelab/ui";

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
            <span className="capitalize">
                {stopping ? "Stopping" : run.state.replaceAll("_", " ")}
            </span>
        </Badge>
    );
}
