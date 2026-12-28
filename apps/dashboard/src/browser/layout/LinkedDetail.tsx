import { Inspector } from "@homelab/ui";
import { History, ScrollText } from "lucide-react";

import { LinkedIncident } from "../features/alerts/LinkedIncident";
import { LinkedBackup } from "../features/backups/LinkedBackup";
import { LinkedDay } from "../features/calendar/LinkedDay";
import { LinkedEvent } from "../features/calendar/LinkedEvent";
import { LinkedResource } from "../features/infrastructure/LinkedResource";
import { JobHistory } from "../features/jobs/JobHistory";
import { RunDetailDialog } from "../features/jobs/RunDetailDialog";
import { LogBrowser } from "../features/logs/LogBrowser";
import type { LogLocation } from "../features/logs/logLocation";
import { RestartActivityDialog } from "../features/maintenance/RestartActivityDialog";
import { ActionReview } from "../features/mira/ActionReview";
import { LinkedTask } from "../features/mira/LinkedTask";
import { MiraRunDetails } from "../features/mira/MiraRunDetails";
import { ReportDetail } from "../features/mira/ReportDetail";
import type { Detail } from "./detailLink";

/** Reuse domain inspectors, including their authorization and refresh logic, outside their owning routes.
 * @param props - Selected record, local filter control and return to the previous level.
 * @returns A single related detail in the current workspace.
 */
export function LinkedDetail({
    detail,
    onClose,
    onFilter,
}: {
    readonly detail: Detail;
    readonly onClose: () => void;
    readonly onFilter: (change: Partial<LogLocation>) => void;
}) {
    switch (detail.kind) {
        case "day": {
            return <LinkedDay date={detail.id} onClose={onClose} />;
        }
        case "event": {
            return <LinkedEvent id={detail.id} onClose={onClose} />;
        }
        case "check": {
            return (
                <ActionReview action={{ kind: "job", id: detail.id }} onClose={onClose} />
            );
        }
        case "job": {
            return <RunDetailDialog id={detail.id} onClose={onClose} />;
        }
        case "agent": {
            return <MiraRunDetails id={detail.id} onClose={onClose} />;
        }
        case "report": {
            return <ReportDetail id={detail.id} onClose={onClose} />;
        }
        case "failures": {
            return (
                <Inspector
                    icon={History}
                    title={
                        detail.view === "failures"
                            ? "Failures and timeouts"
                            : "Failures · Last 24h"
                    }
                    listSort
                    onClose={onClose}
                >
                    <JobHistory embedded view={detail.view} />
                </Inspector>
            );
        }
        case "task": {
            return <LinkedTask number={detail.id} onClose={onClose} />;
        }
        case "logs": {
            return (
                <Inspector title="Logs" icon={ScrollText} onClose={onClose}>
                    <div className="flex h-full min-h-0 flex-col">
                        <LogBrowser location={detail.filters} onChange={onFilter} />
                    </div>
                </Inspector>
            );
        }
        case "notice":
        case "incident": {
            return (
                <LinkedIncident
                    focus={detail.id}
                    kind={detail.kind === "notice" ? "notification" : "incident"}
                    onClose={onClose}
                />
            );
        }
        case "restart": {
            return (
                <RestartActivityDialog
                    kind="notification"
                    id={detail.id}
                    title="Service restarts need attention"
                    onClose={onClose}
                />
            );
        }
        case "backup": {
            return <LinkedBackup id={detail.id} onClose={onClose} />;
        }
        case "inventory": {
            return <LinkedResource search={detail.search} onClose={onClose} />;
        }
    }
}
