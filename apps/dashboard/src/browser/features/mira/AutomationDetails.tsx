import type { MiraAgent, MiraAutomation } from "@homelab/contracts/mira";
import { describeDuration } from "@homelab/contracts/operations";
import {
    ActionGroup,
    Badge,
    Button,
    DetailFacts,
    DetailSection,
    DropdownMenu,
    EmptyState,
    ErrorNotice,
    EventTimeline,
    formatDateTime,
    Inspector,
    OpenArrow,
    QueryStatus,
    Timestamp,
} from "@homelab/ui";
import { Bell, BellOff, Clock, History, ListChecks, Pencil, Play } from "lucide-react";
import { useState } from "react";

import { DetailPanel } from "../../layout/DetailPanel";
import { WorkDuration } from "../jobs/WorkDuration";
import { AgentLabel } from "./AgentLabel";
import { AgentRunStatus } from "./AgentRunStatus";
import { AutomationPreview } from "./AutomationPreview";
import type { ScheduleReading } from "./automationSchedule";
import { miraStatusTone } from "./statusTone";
import { useAgentRuns } from "./useAgentRuns";
import type { ScheduleActions } from "./useAutomationActions";

const delivery = {
    reports: "Every new report",
    changes: "On state changes",
    silent: "Silent, including failures",
};

/** Trace a trigger to its assigned agent and inspect real outcomes without leaving the schedule.
 * @returns The saved instructions, limits, controls and a short, independently refreshed history.
 */
export function AutomationDetails({
    automation,
    reading,
    agent,
    assignment,
    commands,
    onClose,
}: {
    readonly automation: MiraAutomation;
    readonly reading: ScheduleReading;
    readonly agent: MiraAgent | undefined;
    readonly assignment: string;
    readonly commands: ScheduleActions;
    readonly onClose: () => void;
}) {
    const { query, rows } = useAgentRuns("history", null, {
        automationsOnly: true,
        search: "",
        automationId: automation.id,
    });
    const [runId, setRunId] = useState<string>();
    const { icon: Trigger, label, control, state, tone, timeLabel, time } = reading;
    const { schedule, title, prompt } = automation;
    return (
        <Inspector
            title={title}
            compactTitle="Automation"
            returnTo="schedules"
            triggerId={"automation-" + automation.id}
            icon={Trigger}
            titleAccessory={<Badge tone={tone}>{state}</Badge>}
            onClose={onClose}
            footer={
                <div className="space-y-2">
                    {commands.error && <ErrorNotice error={commands.error} />}
                    <div className="flex items-center gap-2">
                        <DropdownMenu
                            label={`Manage ${title}`}
                            actions={commands.more}
                            align="start"
                        />
                        <ActionGroup className="min-w-0 flex-1">
                            <Button
                                variant="secondary"
                                icon={Pencil}
                                onClick={commands.edit}
                                disabled={state === "Stale"}
                            >
                                Edit
                            </Button>
                            <Button
                                icon={Play}
                                onClick={commands.start}
                                busy={commands.busy}
                                disabled={commands.disabled}
                            >
                                Run now
                            </Button>
                        </ActionGroup>
                    </div>
                </div>
            }
        >
            <div className="space-y-4">
                <section
                    aria-label="Schedule and assignment"
                    className="rounded-xl border border-primary-700 bg-surface-card p-3 text-sm wrap-anywhere"
                >
                    <div className="flex items-start gap-2">
                        <Trigger
                            className="mt-0.5 shrink-0 text-accent-300"
                            size={16}
                            aria-hidden="true"
                        />
                        <div className="min-w-0 space-y-1">
                            <p className="font-medium">{label}</p>
                            {schedule.kind === "cron" &&
                                !label.includes(schedule.expression) && (
                                    <code className="text-xs text-primary-400">
                                        {schedule.expression}
                                    </code>
                                )}
                            {timeLabel && (
                                <p className="text-xs text-primary-300">
                                    {timeLabel}
                                    {time && (
                                        <>
                                            {" "}
                                            <Timestamp value={time} />
                                        </>
                                    )}
                                </p>
                            )}
                            {control && !control.enabled && control.reason && (
                                <p className="text-xs text-primary-400">
                                    {control.reason}
                                </p>
                            )}
                        </div>
                    </div>
                    <div
                        className="my-1 ms-2 h-4 border-s border-primary-600"
                        aria-hidden="true"
                    />
                    <AgentLabel agent={automation.settings.agent ? agent : "mira"}>
                        {assignment}
                    </AgentLabel>
                    <div className="mt-3 border-t border-primary-700 pt-3">
                        <DetailFacts
                            layout="row"
                            items={[
                                {
                                    label: "Run limit",
                                    value: describeDuration(automation.budgetSeconds),
                                    icon: Clock,
                                },
                                {
                                    label: "Notifications",
                                    value: delivery[automation.delivery],
                                    icon:
                                        automation.delivery === "silent" ? BellOff : Bell,
                                },
                            ]}
                        />
                    </div>
                </section>
                <AutomationPreview
                    key={automation.id + "-" + automation.version}
                    schedule={schedule}
                    saved={automation}
                />
                <DetailSection
                    title="Recent runs"
                    icon={History}
                    actions={
                        <Button
                            variant="ghost"
                            size="sm"
                            onClick={commands.history}
                            aria-label={`History for ${title}`}
                        >
                            View all <OpenArrow />
                        </Button>
                    }
                >
                    <QueryStatus query={query} label="Loading recent runs…" />
                    {query.isSuccess && rows.length === 0 && (
                        <EmptyState message="No runs for this schedule." />
                    )}
                    {rows.length > 0 && (
                        <EventTimeline
                            events={rows.slice(0, 4).map((run) => ({
                                id: run.id,
                                time: run.createdAt,
                                tone: query.isRefetchError
                                    ? "neutral"
                                    : miraStatusTone(run.state),
                                title: (
                                    <button
                                        type="button"
                                        className="title-link"
                                        aria-label={`Open run by ${run.agent || "agent"} · ${formatDateTime(run.createdAt)}`}
                                        onClick={() => setRunId(run.id)}
                                    >
                                        {run.agent || "Run details"} <OpenArrow />
                                    </button>
                                ),
                                badge: query.isRefetchError ? (
                                    <Badge tone="warning">Stale</Badge>
                                ) : (
                                    <AgentRunStatus run={run} />
                                ),
                                detail: (
                                    <>
                                        <WorkDuration
                                            run={run}
                                            stale={query.isRefetchError}
                                        />
                                        {run.message && (
                                            <span className="line-clamp-2">
                                                {run.message}
                                            </span>
                                        )}
                                    </>
                                ),
                            }))}
                        />
                    )}
                </DetailSection>
                <DetailSection title="Instructions" icon={ListChecks}>
                    <p className="text-sm leading-relaxed wrap-anywhere whitespace-pre-wrap text-primary-300">
                        {prompt}
                    </p>
                </DetailSection>
            </div>
            {runId && (
                <DetailPanel
                    key={runId}
                    initial={{ kind: "agent", id: runId }}
                    onClose={() => setRunId(undefined)}
                />
            )}
        </Inspector>
    );
}
