import { EmptyState, LoadingState, Notice } from "@homelab/ui";
import { Cog } from "lucide-react";
import type { ReactNode } from "react";

import { jobStateLabels } from "../../apps/dashboard/src/browser/features/jobs/jobPresentation";
import { JobStatus } from "../../apps/dashboard/src/browser/features/jobs/JobStatus";
import { securityStates } from "./securityDemo";
import { SecurityExample } from "./SecurityExample";

// One group per component. Each named state renders the real component with local props.
export const examples: Record<string, Record<string, ReactNode>> = {
    Notices: {
        Information: <Notice tone="neutral">Waiting for a free worker.</Notice>,
        Success: <Notice tone="positive">All services are healthy.</Notice>,
        Warning: <Notice tone="warning">The last reading is 15 minutes old.</Notice>,
        Error: <Notice tone="danger">Security verification was cancelled.</Notice>,
    },
    "Worker activity": {
        ...Object.fromEntries(
            Object.entries(jobStateLabels).map(([state, label]) => [
                label,
                <JobStatus
                    key={state}
                    run={{ state: state as keyof typeof jobStateLabels }}
                />,
            ])
        ),
        Stopping: <JobStatus run={{ state: "running", cancelRequested: true }} />,
        Warnings: <JobStatus run={{ state: "succeeded", hasWarnings: true }} />,
        Incomplete: (
            <JobStatus
                run={{
                    state: "succeeded",
                    hasWarnings: true,
                    action: "updates.releases",
                }}
            />
        ),
        Loading: <LoadingState label="Loading job activity…" />,
        Empty: <EmptyState compact icon={Cog} title="No active jobs" />,
    },
    "Edge security": Object.fromEntries(
        securityStates.map((state) => [
            state,
            <SecurityExample key={state} state={state} />,
        ])
    ),
};
