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
    ConfirmDialog,
    DateTimePicker,
    dateTimePickerDefault,
    dateTimePickerTimestamp,
    type DateTimePickerValue,
    dateTimePickerValue,
    Fieldset,
    FormField,
    Input,
    Inspector,
    Select,
    TimePicker,
} from "@homelab/ui";
import {
    Bell,
    CalendarCheck,
    CalendarClock,
    Clock,
    Code2,
    FileText,
    PenLine,
    Repeat,
    Timer,
    Zap,
} from "lucide-react";
import { useId, useState } from "react";

import { api } from "../../api/client";
import { intervalUnit } from "../jobs/scheduleForm";
import { useOperation } from "../operations/useOperation";
import { DashboardMarkdownField } from "./DashboardMarkdownField";
import { EditorActions } from "./EditorActions";
import { FallbackModel } from "./FallbackModel";
import { RecallSettings } from "./RecallSettings";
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

const updateTitle = "Update report";
const updatePrompt =
    "Review the latest software inventory and source dependency checks. Use ops_updates_inventory and ops_releases_dependencies. Separate security updates, other host updates and source changes requiring a pull request. Flag missing, stale or unavailable checks. Recommend next steps only. Do not install, restart or publish changes.";

/**
 * Edit a bounded Mira automation while preserving its independently saved pause state.
 * @returns A shared responsive editor for interval, daily, cron, event and one-time work.
 */
export function AutomationEditor({
    automation,
    onClose,
}: {
    readonly automation?: MiraAutomation | undefined;
    readonly onClose: () => void;
}) {
    const [settings, setSettings] = useState<MiraChatSettings>(
        automation?.settings ?? miraDefaultChatSettings
    );
    const choices = useWorkChoices();
    const [report, setReport] = useState(false);
    const [fallbackModels, setFallbackModels] = useState<string[]>(
        automation?.fallbackModels ?? []
    );
    const [title, setTitle] = useState(automation?.title ?? "");
    const [prompt, setPrompt] = useState(automation?.prompt ?? "");
    const [delivery, setDelivery] = useState<MiraAutomation["delivery"]>(
        automation?.delivery ?? "changes"
    );
    const [schedule, setSchedule] = useState<MiraSchedule>(
        automation?.schedule ?? initial
    );
    const [once, setOnce] = useState<DateTimePickerValue>();
    const unit = intervalUnit(
        automation?.schedule.kind === "interval"
            ? automation.schedule.intervalSeconds
            : 1800
    );
    const [budget, setBudget] = useState(String(automation?.budgetSeconds ?? 900));
    const form = useId();
    const [discarding, setDiscarding] = useState(false);
    const invalid = !title.trim() || !prompt.trim();
    const changedSettings =
        JSON.stringify(settings) !==
        JSON.stringify(automation?.settings ?? miraDefaultChatSettings);
    const dismiss = () => {
        const changed =
            title !== (automation?.title ?? "") ||
            prompt !== (automation?.prompt ?? "") ||
            delivery !== (automation?.delivery ?? "changes") ||
            changedSettings ||
            report ||
            budget !== String(automation?.budgetSeconds ?? 900) ||
            JSON.stringify(fallbackModels) !==
                JSON.stringify(automation?.fallbackModels ?? []) ||
            JSON.stringify(schedule) !==
                JSON.stringify(automation?.schedule ?? initial) ||
            (schedule.kind === "once" &&
                once &&
                dateTimePickerTimestamp(once) !== Date.parse(schedule.at));
        if (changed) setDiscarding(true);
        else onClose();
    };
    const changeTrigger = (kind: MiraSchedule["kind"]) => {
        if (kind === schedule.kind) return;

        if (kind === "daily") setSchedule(initial);
        else if (kind === "interval") setSchedule({ kind, intervalSeconds: 1800 });
        else if (kind === "cron") setSchedule({ kind, expression: "30 9,18 * * *" });
        else if (kind === "once") {
            const value = dateTimePickerDefault(null, Date.now() + 3_600_000);
            setOnce(value);
            setSchedule({ kind, at: value.date.toISOString() });
        } else setSchedule({ kind, event: "task_due" });
    };
    const save = useOperation(() => {
        const timestamp =
            schedule.kind === "once" && once ? dateTimePickerTimestamp(once) : undefined;
        if (timestamp !== undefined && !Number.isFinite(timestamp))
            throw new Error("Choose a valid local date and time.");
        const input = {
            title,
            prompt,
            ...(changedSettings && { settings }),
            fallbackModels,
            delivery,
            schedule:
                timestamp === undefined
                    ? schedule
                    : { kind: "once" as const, at: new Date(timestamp).toISOString() },
            budgetSeconds: Number(budget),
            // A conversation review reads the conversation, which only a memory
            // automation may do.
            kind:
                schedule.kind === "event" && schedule.event === "chat_idle"
                    ? ("memory" as const)
                    : (automation?.kind ??
                      (report ? ("summary" as const) : ("custom" as const))),
        };
        return automation
            ? api.mira.automations.update.mutate({
                  ...input,
                  id: automation.id,
                  version: automation.version,
              })
            : api.mira.automations.create.mutate(input);
    });
    return (
        <>
            <Inspector
                editor
                returnTo="automations"
                icon={CalendarClock}
                title={automation ? "Edit automation" : "New automation"}
                titleAccessory={!automation && <Badge>Starts paused</Badge>}
                onClose={dismiss}
                dismissible={!save.isPending && !discarding}
                footer={
                    <EditorActions
                        label="Save automation"
                        form={form}
                        onClose={dismiss}
                        pending={save.isPending}
                        disabled={invalid}
                        error={save.error}
                    />
                }
            >
                <form
                    id={form}
                    inert={save.isPending}
                    className="@container/automation-editor flex min-w-0 flex-col gap-4"
                    onSubmit={(event) => {
                        event.preventDefault();
                        if (save.isPending || discarding || invalid) return;
                        void save
                            .mutateAsync(undefined)
                            .then(onClose)
                            .catch(() => {});
                    }}
                >
                    {!automation && (
                        <Fieldset
                            legend="Automation type"
                            className="@max-[21rem]/automation-editor:[&_button]:px-1 @max-[18rem]/automation-editor:[&_button]:text-xs @max-[21rem]/automation-editor:[&_svg]:hidden"
                            hideLegend
                            disabled={
                                schedule.kind === "event" &&
                                schedule.event === "chat_idle"
                            }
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
                                    if (!title || title === updateTitle)
                                        setTitle(selected ? updateTitle : "");
                                    if (!prompt || prompt === updatePrompt)
                                        setPrompt(selected ? updatePrompt : "");
                                }}
                            />
                            {report && (
                                <p className="text-xs text-primary-400">
                                    Reads existing checks with the connected account’s
                                    permissions. No installations or restarts.
                                </p>
                            )}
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
                            <div className="@min-[35rem]/automation-editor:hidden">
                                <Select
                                    label="Schedule type"
                                    options={triggers}
                                    value={schedule.kind}
                                    onChange={changeTrigger}
                                />
                            </div>
                            <div className="hidden @min-[35rem]/automation-editor:block">
                                <ChoiceBar
                                    label="Schedule type"
                                    fullWidth
                                    size="field"
                                    options={triggers}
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
                                    options={[
                                        {
                                            value: "agentmail",
                                            label: "AgentMail message",
                                        },
                                        { value: "task_due", label: "Task due" },
                                        ...(!report &&
                                        (!automation ||
                                            automation.kind === "custom" ||
                                            automation.kind === "memory")
                                            ? [
                                                  {
                                                      value: "chat_idle" as const,
                                                      label: "Conversation gone quiet (memory review)",
                                                  },
                                              ]
                                            : []),
                                        {
                                            value: "task_changed",
                                            label: "Task created or changed",
                                        },
                                    ]}
                                    onChange={(event) =>
                                        setSchedule({ kind: "event", event })
                                    }
                                />
                            </Fieldset>
                        )}
                    </div>
                    <div className="grid items-start gap-3 @min-[31rem]/automation-editor:grid-cols-2">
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
                                    <Timer size={15} aria-hidden="true" /> Run limit
                                    (seconds)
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
                            restricted={automation?.kind === "improvement"}
                        />
                    </WorkSettings>
                </form>
            </Inspector>
            {discarding && (
                <ConfirmDialog
                    title="Discard changes?"
                    description="Your changes to this automation have not been saved."
                    confirmLabel="Discard"
                    onClose={() => setDiscarding(false)}
                    onConfirm={onClose}
                />
            )}
        </>
    );
}
