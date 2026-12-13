import { PageHeader, SectionContent, SectionViews } from "@homelab/ui";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { ListChecks } from "lucide-react";
import * as v from "valibot";

import { JobHistory } from "../features/jobs/JobHistory";
import { jobLocation } from "../features/jobs/jobLocation";
import { RunDetailDialog } from "../features/jobs/RunDetailDialog";
import { SchedulesPanel } from "../features/jobs/SchedulesPanel";
import { WorkerPanel } from "../features/jobs/WorkerPanel";
import { CodeJobs } from "../features/mira/CodeJobs";
import { CodeLibrary } from "../features/mira/CodeLibrary";
import { MiraRunDetails } from "../features/mira/MiraRunDetails";
import { MiraRunHistory } from "../features/mira/MiraRunHistory";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

/**
 * Compose operational views without coupling their state or implementation.
 * @returns The jobs workspace within the shared dashboard shell.
 */
export function Jobs() {
    const { run, agentRun, history } = v.parse(jobLocation, useSearch({ from: "/jobs" }));
    useLinkedDialogFocus(run ?? agentRun);
    const navigate = useNavigate({ from: "/jobs" });
    function closeRun() {
        void navigate({
            to: "/jobs",
            search: history ? { history } : {},
            hash: true,
            hashScrollIntoView: false,
            resetScroll: false,
            replace: true,
        });
    }
    return (
        <>
            <PageHeader icon={ListChecks} title="Jobs" />
            <SectionViews
                label="Jobs sections"
                sections={[
                    {
                        id: "workers",
                        label: "Activity",
                        content: (
                            <>
                                <WorkerPanel />
                                <div
                                    id="queue"
                                    className="scroll-mt-18 [overflow-anchor:none]"
                                >
                                    <SectionContent label="Queued and running" embedded>
                                        <JobHistory
                                            view="active"
                                            title="Queued and running"
                                        />
                                    </SectionContent>
                                </div>
                            </>
                        ),
                    },
                    {
                        id: "schedules",
                        list: true,
                        label: "Schedules",
                        content: <SchedulesPanel />,
                    },
                    {
                        id: "history",
                        list: true,
                        label: "Job history",
                        content: (
                            <JobHistory
                                view={history ?? "recent"}
                                onHistoryChange={(view) =>
                                    void navigate({
                                        to: "/jobs",
                                        search:
                                            view === "recent" ? {} : { history: view },
                                        hash: "history",
                                        hashScrollIntoView: false,
                                        resetScroll: false,
                                    })
                                }
                            />
                        ),
                    },
                    {
                        id: "mira-runs",
                        list: true,
                        label: "Agent runs",
                        content: <MiraRunHistory />,
                    },
                    {
                        id: "code-jobs",
                        list: true,
                        label: "Code jobs",
                        content: <CodeJobs />,
                    },
                    {
                        id: "code-changes",
                        list: true,
                        label: "Code changes",
                        content: <CodeLibrary />,
                    },
                ]}
            />
            {agentRun ? (
                <MiraRunDetails id={agentRun} onClose={closeRun} />
            ) : (
                run && <RunDetailDialog id={run} onClose={closeRun} />
            )}
        </>
    );
}
