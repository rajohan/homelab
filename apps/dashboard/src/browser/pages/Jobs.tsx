import { InventoryToolbar, PageHeader, SectionViews, Select } from "@homelab/ui";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { History, ListChecks } from "lucide-react";
import * as v from "valibot";

import { JobHistory } from "../features/jobs/JobHistory";
import { jobLocation } from "../features/jobs/jobLocation";
import { RunDetailDialog } from "../features/jobs/RunDetailDialog";
import { SchedulesPanel } from "../features/jobs/SchedulesPanel";
import { WorkerPanel } from "../features/jobs/WorkerPanel";
import { ActionReview } from "../features/mira/ActionReview";
import { AutomationLink } from "../features/mira/AutomationLink";
import { CodeHistory } from "../features/mira/CodeHistory";
import { MiraRunDetails } from "../features/mira/MiraRunDetails";
import { MiraRunHistory } from "../features/mira/MiraRunHistory";
import { choice } from "../features/operator/savedViews";
import { useInspectorRoute } from "../layout/useInspectorSelection";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

/**
 * Compose operational views without coupling their state or implementation.
 * @returns The jobs workspace within the shared dashboard shell.
 */
export function Jobs() {
    const { run, agentRun, history, check, change } = v.parse(
        jobLocation,
        useSearch({ from: "/jobs" })
    );
    const codeRecord = (check && "job:" + check) || (change && "code:" + change);
    const runKind = agentRun ? "agent-run" : "job";
    const record = agentRun ?? run ?? codeRecord;
    useInspectorRoute(record, closeRun);
    useLinkedDialogFocus(record, agentRun || run ? runKind : "code-record");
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
    function setHistory(view: NonNullable<typeof history> | "recent") {
        void navigate({
            to: "/jobs",
            search: view === "recent" ? {} : { history: view },
            hash: "history",
            hashScrollIntoView: false,
            resetScroll: false,
        });
    }
    const historyFilter = (
        <Select
            label="Job history filter"
            value={history ?? "recent"}
            options={[
                {
                    value: "recent",
                    label: "All completed jobs",
                },
                {
                    value: "failures24h",
                    label: "Failures and timeouts · 24h",
                },
                {
                    value: "failures",
                    label: "All failures and timeouts",
                },
                {
                    value: "warnings",
                    label: "Warnings",
                },
                { value: "code", label: "Code runs and PRs" },
            ]}
            onChange={setHistory}
        />
    );
    return (
        <>
            <PageHeader
                actions={<AutomationLink event="job_failed" />}
                icon={ListChecks}
                title="Jobs"
            />
            <SectionViews
                label="Jobs sections"
                sections={[
                    {
                        id: "workers",
                        list: true,
                        label: "Activity",
                        content: <WorkerPanel />,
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
                        content:
                            history === "code" ? (
                                <>
                                    <InventoryToolbar
                                        title="Job history"
                                        icon={History}
                                        filter={historyFilter}
                                    />
                                    <CodeHistory />
                                </>
                            ) : (
                                <JobHistory
                                    filter={historyFilter}
                                    view={history ?? "recent"}
                                    saved={{
                                        scope: choice(
                                            history ?? "recent",
                                            [
                                                "recent",
                                                "failures24h",
                                                "failures",
                                                "warnings",
                                            ],
                                            setHistory
                                        ),
                                    }}
                                />
                            ),
                    },
                    {
                        id: "mira-runs",
                        list: true,
                        label: "Agent runs",
                        content: <MiraRunHistory />,
                    },
                ]}
            />
            {!run && !agentRun && (check || change) && (
                <ActionReview
                    key={check ? "job" + check : "code" + change}
                    action={
                        check ? { kind: "job", id: check } : { kind: "code", id: change! }
                    }
                    onClose={closeRun}
                />
            )}
            {agentRun ? (
                <MiraRunDetails id={agentRun} onClose={closeRun} />
            ) : (
                run && <RunDetailDialog id={run} onClose={closeRun} />
            )}
        </>
    );
}
