import { AgentActivity } from "./AgentActivity";
import { ConnectionStatus } from "./ConnectionStatus";
import { InfrastructureHealth } from "./InfrastructureHealth";
import { MonitoredDirectory } from "./MonitoredDirectory";
import { OperationsSummary } from "./OperationsSummary";
import { OperatorRequests } from "./OperatorRequests";
import { PrioritySummary } from "./PrioritySummary";
import { RecentActivity } from "./RecentActivity";
import { useOverviewReadings } from "./useOverviewReadings";

const panelPair =
    "grid min-w-0 gap-4 empty:hidden sm:gap-5 overview-split:grid-cols-2 [&>:only-child]:col-span-full";

/** Render live operational priorities, infrastructure and activity from independently refreshed domains.
 * @returns The authenticated overview with canonical detail links and explicit partial-data states.
 */
export function OperationsOverview() {
    const r = useOverviewReadings();
    return (
        <div className="overview @container/overview flex min-w-0 flex-col gap-4 sm:gap-5">
            {r.unavailable ? (
                <ConnectionStatus
                    busy={r.retrying}
                    onRetry={r.retry}
                    disconnected={r.disconnected}
                />
            ) : (
                <PrioritySummary readings={r} />
            )}
            <div className={panelPair}>
                <OperatorRequests
                    inbox={r.inbox}
                    drafts={r.drafts}
                    blocked={r.blocked}
                    disconnected={r.disconnected}
                />
                <AgentActivity agents={r.agents} disconnected={r.disconnected} />
            </div>
            {!r.unavailable && <InfrastructureHealth infra={r.infra} />}
            <div className={panelPair}>
                {!r.unavailable && <OperationsSummary readings={r} />}
                <RecentActivity recent={r.recent} disconnected={r.disconnected} />
            </div>
            {!r.unavailable && <MonitoredDirectory readings={r} />}
        </div>
    );
}
