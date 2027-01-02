import { cronExpressionMaxLength } from "@homelab/contracts/generated/tools";
import {
    type MiraAutomation,
    type MiraChatSettings,
    miraDefaultChatSettings,
    type MiraSchedule,
} from "@homelab/contracts/mira";
import {
    Badge,
    ChoiceBar,
    DateTimePicker,
    dateTimePickerDefault,
    dateTimePickerTimestamp,
    type DateTimePickerValue,
    dateTimePickerValue,
    Fieldset,
    FormField,
    Input,
    Select,
    Switch,
    TimePicker,
} from "@homelab/ui";
import {
    Bell,
    CalendarCheck,
    CalendarClock,
    ChevronDown,
    Clock,
    Code2,
    FileText,
    Mail,
    PenLine,
    Repeat,
    Timer,
    Wrench,
    Zap,
} from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { MaintenanceFields } from "../calendar/MaintenanceFields";
import { completeScope, type MaintenanceDraft } from "../calendar/maintenanceScope";
import { intervalUnit } from "../jobs/scheduleForm";
import { RecordEditor } from "../operations/RecordEditor";
import { useOperation } from "../operations/useOperation";
import { AutomationConditions } from "./AutomationConditions";
import { AutomationFlow } from "./AutomationFlow";
import { AutomationPreview } from "./AutomationPreview";
import {
    automationEvents,
    type EventSchedule,
    type Investigation,
    investigation,
    isInvestigation,
    mailLabels,
    operationsEvents,
    scheduleMail,
} from "./automationSchedule";
import { DashboardMarkdownField } from "./DashboardMarkdownField";
import { FallbackModel } from "./FallbackModel";
import { RecallSettings } from "./RecallSettings";
import type { CodeSchedule } from "./useAutomationActions";
import { useFlows } from "./useFlows";
import { useWorkChoices } from "./useWorkChoices";
import { WorkSettings } from "./WorkSettings";

const triggers = [
    { value: "daily", label: "Daily", icon: Clock },
    { value: "interval", label: "Interval", icon: Repeat },
    { value: "cron", label: "Cron", icon: Code2 },
    { value: "once", label: "Once", icon: CalendarCheck },
    { value: "event", label: "Event", icon: Zap },
] as const;
const initial: MiraSchedule = { kind: "daily", time: "07:30" };

const investigatePrompt =
    "Investigate the affected resource using current dashboard evidence. Report the impact, likely cause, what you verified, and the safest next action. State which checks were unavailable.";
const investigationTitle = (event: Investigation) =>
    "Investigate · " + operationsEvents[event].label;
const updateTitle = "Update report";
const docsTitle = "Publish approved documentation";
const docsPrompt =
    "Check current main and existing pull requests. Prepare a draft PR for the exact Knowledge edit approved by the operator. Leave merge and deployment to the operator.";
const forReview = (key: string) =>
    key === "documentation_approved" || key === "cloudflare_changed";
const edgeTitle = "Review Cloudflare ranges";
const edgePrompt =
    "Review the confirmed Cloudflare IP changes and prepare one draft pull request covering both Edge lists. Leave deployment to the operator.";
const updatePrompt =
    "Review the latest software inventory and source dependency checks. Use ops_updates_inventory and ops_releases_dependencies. Separate security updates, other host updates and source changes requiring a pull request. Flag missing, stale or unavailable checks. Recommend next steps only. Do not install, restart or publish changes.";

/**
 * Edit a bounded Mira automation while preserving its independently saved pause state.
 * @returns A shared responsive editor for interval, daily, cron, event and one-time work.
 */
export function AutomationEditor({
    automation,
    preset,
    onCodeSaved,
    onClose,
}: {
    readonly preset?: Investigation | undefined;
    readonly automation?: MiraAutomation | undefined;
    readonly onCodeSaved: (
        automation: CodeSchedule,
        pausedVersion: number | null
    ) => void;
    readonly onClose: () => void;
}) {
    const [settings, setSettings] = useState<MiraChatSettings>(
        automation?.settings ?? miraDefaultChatSettings
    );
    const choices = useWorkChoices();
    const [flow, setFlow] = useState(automation?.flow ?? undefined);
    const changedFlow =
        flow?.id !== automation?.flow?.id || flow?.version !== automation?.flow?.version;
    const [report, setReport] = useState(false);
    const [code, setCode] = useState(automation?.kind === "improvement");
    const [fallbackModels, setFallbackModels] = useState<string[]>(
        automation?.fallbackModels ?? []
    );
    const [title, setTitle] = useState(
        automation?.title ?? (preset ? investigationTitle(preset) : "")
    );
    const [prompt, setPrompt] = useState(
        automation?.prompt ?? (preset ? investigatePrompt : "")
    );
    const [delivery, setDelivery] = useState<MiraAutomation["delivery"]>(
        automation?.delivery ?? "changes"
    );
    const [schedule, setSchedule] = useState<MiraSchedule>(
        automation?.schedule ?? (preset ? investigation(preset) : initial)
    );
    const [once, setOnce] = useState<DateTimePickerValue>();
    const unit = intervalUnit(
        automation?.schedule.kind === "interval"
            ? automation.schedule.intervalSeconds
            : 1800
    );
    const [budget, setBudget] = useState(String(automation?.budgetSeconds ?? 900));
    const active =
        schedule.kind === "event" && isInvestigation(schedule.event)
            ? schedule.event
            : undefined;
    const review = schedule.kind === "event" && forReview(schedule.event);
    const chooseEvent = (event: EventSchedule["event"]) => {
        const next = isInvestigation(event) ? event : undefined;
        const edge = event === "cloudflare_changed";
        const documentation = event === "documentation_approved";
        if (!automation) {
            let defaultTitle = "";
            let defaultPrompt = "";
            if (edge) {
                defaultTitle = edgeTitle;
                defaultPrompt = edgePrompt;
            } else if (documentation) {
                defaultTitle = docsTitle;
                defaultPrompt = docsPrompt;
            }
            if (
                !title ||
                title === edgeTitle ||
                title === docsTitle ||
                title === updateTitle ||
                (active && title === investigationTitle(active))
            )
                setTitle(next ? investigationTitle(next) : defaultTitle);
            if (
                !prompt ||
                prompt === updatePrompt ||
                prompt === investigatePrompt ||
                prompt === edgePrompt ||
                prompt === docsPrompt
            )
                setPrompt(next ? investigatePrompt : defaultPrompt);
        }
        if (next || forReview(event)) setReport(false);
        if (next || event === "chat_idle") setCode(false);
        setSchedule(next ? investigation(next) : { kind: "event", event });
    };
    const [planned, setPlanned] = useState(!!automation?.maintenance);
    const [scope, setScope] = useState<MaintenanceDraft>(
        automation?.maintenance ?? { targets: [], deferRules: [] }
    );
    const custom =
        !report &&
        !active &&
        !review &&
        (!automation ||
            automation.kind === "custom" ||
            automation.kind === "improvement");
    const timedCustom = custom && schedule.kind !== "event";
    const codeLabel = (
        <span className="inline-flex items-center gap-2">
            <Code2 size={15} aria-hidden="true" />
            Code changes
        </span>
    );
    const triggerOptions =
        timedCustom && code ? triggers.filter((t) => t.value !== "event") : triggers;
    const windowEnabled = timedCustom && planned && !code;
    const maintenance = windowEnabled && completeScope(scope) ? scope : undefined;
    const invalid = !title.trim() || !prompt.trim() || (windowEnabled && !maintenance);
    const runKind = (): MiraAutomation["kind"] => {
        if (active) return "summary";
        if (review) return "improvement";
        if (schedule.kind === "event" && schedule.event === "chat_idle") return "memory";
        if (custom) return timedCustom && code ? "improvement" : "custom";
        return automation?.kind ?? (report ? "summary" : "custom");
    };
    const mail = scheduleMail(runKind(), schedule);
    const [selectedMail, setMail] = useState(automation?.mailScope);
    const defaultMail = automation ? "none" : mail.initial;
    const mailScope =
        selectedMail && mail.options.includes(selectedMail) ? selectedMail : defaultMail;
    const changedSettings =
        JSON.stringify(settings) !==
        JSON.stringify(automation?.settings ?? miraDefaultChatSettings);
    const dirty =
        title !== (automation?.title ?? (preset ? investigationTitle(preset) : "")) ||
        prompt !== (automation?.prompt ?? (preset ? investigatePrompt : "")) ||
        delivery !== (automation?.delivery ?? "changes") ||
        mailScope !== (automation?.mailScope ?? mail.initial) ||
        changedSettings ||
        changedFlow ||
        windowEnabled !== !!automation?.maintenance ||
        (windowEnabled &&
            JSON.stringify(scope) !== JSON.stringify(automation?.maintenance)) ||
        report ||
        code !== (automation?.kind === "improvement") ||
        budget !== String(automation?.budgetSeconds ?? 900) ||
        JSON.stringify(fallbackModels) !==
            JSON.stringify(automation?.fallbackModels ?? []) ||
        JSON.stringify(schedule) !==
            JSON.stringify(
                automation?.schedule ?? (preset ? investigation(preset) : initial)
            ) ||
        (schedule.kind === "once" &&
            !!once &&
            dateTimePickerTimestamp(once) !== Date.parse(schedule.at));
    const changeTrigger = (kind: MiraSchedule["kind"]) => {
        if (kind === schedule.kind) return;
        if (review && !automation) {
            if (title === edgeTitle || title === docsTitle) setTitle("");
            if (prompt === edgePrompt || prompt === docsPrompt) setPrompt("");
        }

        if (kind === "daily") setSchedule(initial);
        else if (kind === "interval") setSchedule({ kind, intervalSeconds: 1800 });
        else if (kind === "cron") setSchedule({ kind, expression: "30 9,18 * * *" });
        else if (kind === "once") {
            const value = dateTimePickerDefault(null, Date.now() + 3_600_000);
            setOnce(value);
            setSchedule({ kind, at: value.date.toISOString() });
        } else setSchedule({ kind, event: "task_due" });
    };
    const [preview, showPreview] = useState(false);
    const timestamp =
        schedule.kind === "once" && once ? dateTimePickerTimestamp(once) : undefined;
    const selectedSchedule: MiraSchedule =
        timestamp !== undefined && Number.isFinite(timestamp)
            ? { kind: "once", at: new Date(timestamp).toISOString() }
            : schedule;
    const directory = useFlows();
    const selfReview =
        runKind() === "improvement" &&
        !!settings.agent &&
        !!flow &&
        !!directory.data?.some(
            (item) =>
                item.id === flow.id &&
                item.version === flow.version &&
                item.steps.some(
                    (step) => step.kind === "review" && step.agentId === settings.agent
                )
        );
    const save = useOperation(async () => {
        if (timestamp !== undefined && !Number.isFinite(timestamp))
            throw new Error("Choose a valid local date and time.");
        const input = {
            title,
            prompt,
            ...(changedSettings && { settings }),
            fallbackModels,
            delivery,
            mailScope,
            schedule: selectedSchedule,
            ...(flow && { flow }),
            ...(maintenance && { maintenance }),
            budgetSeconds: Number(budget),
            kind: runKind(),
        };
        const { id, version, pausedVersion } = await (automation
            ? api.mira.automations.update.mutate({
                  ...input,
                  id: automation.id,
                  version: automation.version,
              })
            : api.mira.automations.create.mutate(input));
        if (input.kind === "improvement") {
            onCodeSaved(
                { id, version, title, schedule: selectedSchedule },
                pausedVersion
            );
        }
    });
    return (
        <RecordEditor
            kind="automation"
            editing={!!automation}
            submitLabel={
                runKind() === "improvement" ? "Save and review" : "Save automation"
            }
            accessory={!automation && <Badge>Starts paused</Badge>}
            dirty={dirty}
            invalid={invalid || selfReview}
            error={save.error}
            pending={save.isPending}
            onSave={() => save.mutateAsync(undefined)}
            onClose={onClose}
        >
            {!automation && !active && !review && (
                <Fieldset
                    legend="Automation type"
                    className="@max-[21rem]/record-editor:[&_button]:px-1 @max-[18rem]/record-editor:[&_button]:text-xs @max-[21rem]/record-editor:[&_svg]:hidden"
                    hideLegend
                    disabled={schedule.kind === "event" && schedule.event === "chat_idle"}
                >
                    <ChoiceBar
                        fullWidth
                        size="field"
                        label="Automation type"
                        value={report ? "report" : "custom"}
                        options={[
                            { value: "custom", label: "Custom", icon: PenLine },
                            {
                                value: "report",
                                label: "Update report",
                                icon: FileText,
                            },
                        ]}
                        onChange={(type) => {
                            const selected = type === "report";
                            setReport(selected);
                            if (selected) setCode(false);
                            if (!title || title === updateTitle)
                                setTitle(selected ? updateTitle : "");
                            if (!prompt || prompt === updatePrompt)
                                setPrompt(selected ? updatePrompt : "");
                        }}
                    />
                </Fieldset>
            )}
            <FormField label="Title">
                <Input
                    required
                    maxLength={160}
                    value={title}
                    onChange={(event) => setTitle(event.target.value)}
                />
            </FormField>
            <DashboardMarkdownField
                label="Instructions"
                required
                maxLength={32_000}
                value={prompt}
                onChange={setPrompt}
            />
            <div className="min-w-0 space-y-3 rounded-xl border border-primary-700 bg-surface-card p-3">
                <Fieldset legend="Trigger">
                    <div className="@min-[35rem]/record-editor:hidden">
                        <Select
                            label="Schedule type"
                            options={triggerOptions}
                            value={schedule.kind}
                            onChange={changeTrigger}
                        />
                    </div>
                    <div className="hidden @min-[35rem]/record-editor:block">
                        <ChoiceBar
                            label="Schedule type"
                            fullWidth
                            size="field"
                            options={triggerOptions}
                            value={schedule.kind}
                            onChange={changeTrigger}
                        />
                    </div>
                </Fieldset>
                {schedule.kind === "daily" && (
                    <TimePicker
                        label="Daily time · Europe/Oslo"
                        value={schedule.time}
                        onChange={(time) => setSchedule({ kind: "daily", time })}
                    />
                )}
                {schedule.kind === "interval" && (
                    <FormField label={unit.label}>
                        <Input
                            type="number"
                            required
                            min={60 / unit.scale}
                            max={2_592_000 / unit.scale}
                            value={
                                schedule.intervalSeconds
                                    ? schedule.intervalSeconds / unit.scale
                                    : ""
                            }
                            onChange={(event) =>
                                setSchedule({
                                    kind: "interval",
                                    intervalSeconds:
                                        Number(event.target.value) * unit.scale,
                                })
                            }
                        />
                    </FormField>
                )}
                {schedule.kind === "cron" && (
                    <FormField label="Five-field cron · Europe/Oslo">
                        <Input
                            value={schedule.expression}
                            required
                            maxLength={cronExpressionMaxLength}
                            onChange={(event) =>
                                setSchedule({
                                    kind: "cron",
                                    expression: event.target.value,
                                })
                            }
                        />
                    </FormField>
                )}
                {schedule.kind === "once" && (
                    <DateTimePicker
                        label="Run at"
                        value={once ?? dateTimePickerValue(schedule.at)}
                        onChange={setOnce}
                    />
                )}
                {schedule.kind === "event" && (
                    <Fieldset legend="Event">
                        <Select
                            label="Trigger event"
                            value={schedule.event}
                            options={Object.entries(automationEvents)
                                .filter(([key]) => {
                                    if (code && review) return forReview(key);
                                    if (forReview(key))
                                        return (
                                            !automation ||
                                            automation.kind === "improvement"
                                        );
                                    if (key === "chat_idle")
                                        return (
                                            !report &&
                                            (!automation ||
                                                automation.kind === "custom" ||
                                                automation.kind === "memory")
                                        );
                                    return (
                                        !isInvestigation(key) ||
                                        !automation ||
                                        automation.kind === "summary" ||
                                        automation.kind === "custom"
                                    );
                                })
                                .map(([key, info]) => ({
                                    value: key as EventSchedule["event"],
                                    label: info.label,
                                    icon: info.icon,
                                }))}
                            onChange={chooseEvent}
                        />
                        {active && schedule.conditions && (
                            <AutomationConditions
                                event={active}
                                rule={schedule.conditions}
                                onChange={(conditions) =>
                                    setSchedule({ ...schedule, conditions })
                                }
                            />
                        )}
                    </Fieldset>
                )}
                <details
                    className="group/preview border-t border-primary-700 pt-2"
                    onToggle={(event) => showPreview(event.currentTarget.open)}
                >
                    <summary className="flex cursor-pointer list-none items-center gap-2 rounded-lg p-2 text-sm font-medium hover:bg-white/5 focus-visible:outline-2 focus-visible:outline-accent-300">
                        <CalendarClock
                            size={16}
                            aria-hidden="true"
                            className="text-accent-300"
                        />
                        Preview and test
                        <ChevronDown
                            size={16}
                            aria-hidden="true"
                            className="ml-auto transition-transform group-open/preview:rotate-180 motion-reduce:transition-none"
                        />
                    </summary>
                    {preview && (
                        <div className="pt-2">
                            {timestamp !== undefined && !Number.isFinite(timestamp) ? (
                                <p className="text-sm text-amber-300">
                                    Choose a valid local date and time.
                                </p>
                            ) : (
                                <AutomationPreview
                                    key={JSON.stringify([selectedSchedule, flow])}
                                    schedule={selectedSchedule}
                                    flow={flow}
                                    saved={
                                        automation &&
                                        !changedFlow &&
                                        JSON.stringify(selectedSchedule) ===
                                            JSON.stringify(automation.schedule)
                                            ? automation
                                            : undefined
                                    }
                                />
                            )}
                        </div>
                    )}
                </details>
            </div>
            <div className="grid items-start gap-3 @min-[31rem]/record-editor:grid-cols-2">
                <Fieldset
                    legend={
                        <span className="inline-flex items-center gap-1.5">
                            <Bell size={15} aria-hidden="true" /> Notifications
                        </span>
                    }
                >
                    <Select
                        label="Report notifications"
                        value={delivery}
                        options={[
                            { value: "changes", label: "On state changes" },
                            { value: "reports", label: "Every new report" },
                            { value: "silent", label: "Silent" },
                        ]}
                        onChange={setDelivery}
                    />
                </Fieldset>
                <FormField
                    label={
                        <span className="inline-flex items-center gap-1.5">
                            <Timer size={15} aria-hidden="true" /> Run limit (seconds)
                        </span>
                    }
                >
                    <Input
                        required
                        type="number"
                        min={30}
                        max={3600}
                        value={budget}
                        onChange={(event) => setBudget(event.target.value)}
                    />
                </FormField>
            </div>
            {delivery === "silent" && (
                <p className="text-sm text-primary-400">
                    Reports stay in the dashboard. Silent also suppresses failure
                    notifications.
                </p>
            )}
            {(timedCustom || review) && (
                <div className="space-y-2 rounded-xl border border-primary-700 bg-surface-card p-3">
                    {review ? (
                        <>
                            <div className="flex flex-wrap items-center gap-2 text-sm font-medium text-primary-200">
                                {codeLabel}
                                <Badge tone="info">Required</Badge>
                            </div>
                            <p className="text-sm text-primary-300">
                                {schedule.event === "documentation_approved"
                                    ? "Each draft PR needs a separate Knowledge review. Only the approved Markdown file can change."
                                    : "Only confirmed range changes in the two Edge lists can go into a draft PR."}{" "}
                                Review permission after saving.
                            </p>
                        </>
                    ) : (
                        <Switch
                            label={codeLabel}
                            checked={code}
                            disabled={save.isPending || windowEnabled}
                            onChange={setCode}
                        />
                    )}
                    {timedCustom && code && (
                        <p className="text-sm text-primary-300">
                            Review permission after saving. Checked changes can open a
                            draft PR.
                        </p>
                    )}
                    {windowEnabled && (
                        <p className="text-sm text-primary-400">
                            Turn off maintenance to request code changes.
                        </p>
                    )}
                </div>
            )}
            {timedCustom && !code && (
                <div className="space-y-3 rounded-xl border border-primary-700 bg-surface-card p-3">
                    <Switch
                        label={
                            <span className="inline-flex items-center gap-2">
                                <Wrench size={15} aria-hidden="true" />
                                Maintenance while running
                            </span>
                        }
                        checked={planned}
                        disabled={save.isPending}
                        onChange={setPlanned}
                    />
                    {planned && (
                        <MaintenanceFields value={scope} onChange={setScope} scheduled />
                    )}
                </div>
            )}
            {mail.options.length > 1 && (
                <Fieldset
                    legend={
                        <span className="inline-flex items-center gap-1.5">
                            <Mail size={15} aria-hidden="true" /> Mail access
                        </span>
                    }
                >
                    <Select
                        label="Mail access"
                        value={mailScope}
                        onChange={setMail}
                        options={mail.options.map((value) => ({
                            value,
                            label: mailLabels[value],
                        }))}
                        disabled={save.isPending}
                    />
                </Fieldset>
            )}
            <AutomationFlow
                pin={flow}
                onChange={setFlow}
                disabled={save.isPending}
                selfReview={selfReview}
            />
            <WorkSettings
                choices={choices}
                scope="Automation"
                settings={settings}
                onChange={setSettings}
                disabled={save.isPending}
                fallback={fallbackModels.length > 0}
            >
                <FallbackModel
                    agent={settings.agent}
                    value={fallbackModels}
                    onChange={setFallbackModels}
                    choices={choices}
                    disabled={save.isPending}
                />

                <RecallSettings
                    settings={settings}
                    onChange={setSettings}
                    disabled={save.isPending}
                    restricted={runKind() === "improvement"}
                />
            </WorkSettings>
        </RecordEditor>
    );
}
