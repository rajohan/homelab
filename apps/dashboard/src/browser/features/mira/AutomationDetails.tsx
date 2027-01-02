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
import {
    Bell,
    BellOff,
    Clock,
    History,
    ListChecks,
    Mail,
    Pencil,
    Play,
    Wrench,
} from "lucide-react";
import { useState } from "react";

import { DetailPanel } from "../../layout/DetailPanel";
import { incidentTitle } from "../alerts/incidentTitle";
import { maintenanceTarget } from "../calendar/maintenanceScope";
import { WorkDuration } from "../jobs/WorkDuration";
import { AgentLabel } from "./AgentLabel";
import { AgentRunStatus } from "./AgentRunStatus";
import { AutomationFlow } from "./AutomationFlow";
import { AutomationPreview } from "./AutomationPreview";
import { mailLabels, type ScheduleReading } from "./automationSchedule";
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
    const { maintenance, schedule, title, prompt } = automation;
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
                            {commands.canRun && (
                                <Button
                                    icon={Play}
                                    onClick={commands.start}
                                    busy={commands.busy}
                                    disabled={commands.disabled}
                                >
                                    Run now
                                </Button>
                            )}
                        </ActionGroup>
                    </div>
                </div>
            }
        >
            <div className="space-y-4">
                <section
                    aria-label="Schedule and assignment"
                    className="flex flex-col rounded-xl border border-primary-700 bg-surface-card p-3 text-sm wrap-anywhere"
                >
                    <div className="flex gap-1.5">
                        <div
                            aria-hidden="true"
                            className="flex shrink-0 flex-col items-center gap-1 py-0.5"
                        >
                            <Trigger size={16} className="text-accent-300" />
                            <span className="w-px flex-1 bg-primary-600" />
                        </div>
                        <div className="min-w-0 space-y-1 pb-2">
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
                    <AgentLabel agent={automation.settings.agent ? agent : "mira"}>
                        {automation.flow && "Lead · "}
                        {assignment}
                    </AgentLabel>
                    {automation.flow && (
                        <div className="mt-3 border-t border-primary-700 pt-3">
                            <AutomationFlow pin={automation.flow} />
                        </div>
                    )}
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
                                    label: "Mail access",
                                    value: mailLabels[automation.mailScope],
                                    icon: Mail,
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
                    {maintenance && (
                        <div className="mt-3 flex items-start gap-2 border-t border-primary-700 pt-3">
                            <Wrench
                                size={16}
                                className="mt-0.5 shrink-0 text-accent-300"
                                aria-hidden="true"
                            />
                            <div className="min-w-0">
                                <p className="font-medium">Maintenance while running</p>
                                {maintenance.targets.slice(0, 3).map((target) => (
                                    <p key={target.host} className="text-primary-300">
                                        {maintenanceTarget(target)}
                                    </p>
                                ))}
                                {maintenance.targets.length > 3 && (
                                    <p className="text-primary-300">
                                        +{maintenance.targets.length - 3} more
                                    </p>
                                )}
                                {maintenance.deferRules.length > 0 && (
                                    <p className="mt-1 text-xs text-primary-300">
                                        Defer investigation ·{" "}
                                        {maintenance.deferRules
                                            .slice(0, 2)
                                            .map((name) => incidentTitle(name))
                                            .join(", ")}
                                        {maintenance.deferRules.length > 2 &&
                                            " +" + (maintenance.deferRules.length - 2)}
                                    </p>
                                )}
                            </div>
                        </div>
                    )}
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
