import { cronExpressionMaxLength } from "@homelab/contracts/generated/tools";
import {
    type MiraAutomation,
    type MiraChatSettings,
    miraDefaultChatSettings,
    type MiraSchedule,
} from "@homelab/contracts/mira";
import {
    DateTimePicker,
    dateTimePickerTimestamp,
    type DateTimePickerValue,
    dateTimePickerValue,
    Fieldset,
    FormField,
    Input,
    MarkdownField,
    Modal,
    Select,
    TimePicker,
} from "@homelab/ui";
import { CalendarClock } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { intervalUnit } from "../jobs/scheduleForm";
import { useOperation } from "../operations/useOperation";
import { EditorActions } from "./EditorActions";
import { FallbackModel } from "./FallbackModel";
import { RecallSettings } from "./RecallSettings";
import { useChatModels } from "./useChatModels";
import { WorkSettings } from "./WorkSettings";

const updateTitle = "Update report";
const updatePrompt =
    "Review the latest software inventory and source dependency checks. Use ops_updates_inventory and ops_releases_dependencies. Separate security updates, other host updates and source changes requiring a pull request. Flag missing, stale or unavailable checks. Recommend next steps only. Do not install, restart or publish changes.";

/**
 * Edit a bounded Mira automation while preserving its independently saved pause state.
 * @returns A shared responsive editor for interval, daily, cron, event and one-time work.
 */
export function AutomationEditor({
    automation,
    agentMailAvailable = false,
    onClose,
}: {
    readonly automation?: MiraAutomation | undefined;
    readonly agentMailAvailable?: boolean;
    readonly onClose: () => void;
}) {
    const [settings, setSettings] = useState<MiraChatSettings>(
        automation?.settings ?? miraDefaultChatSettings
    );
    const models = useChatModels();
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
        automation?.schedule ?? { kind: "daily", time: "07:30" }
    );
    const [once, setOnce] = useState<DateTimePickerValue>();
    const unit = intervalUnit(
        automation?.schedule.kind === "interval"
            ? automation.schedule.intervalSeconds
            : 1800
    );
    const [budget, setBudget] = useState(String(automation?.budgetSeconds ?? 900));
    const save = useOperation(() => {
        const timestamp =
            schedule.kind === "once" && once ? dateTimePickerTimestamp(once) : undefined;
        if (timestamp !== undefined && !Number.isFinite(timestamp))
            throw new Error("Choose a valid local date and time.");
        const input = {
            title,
            prompt,
            ...(JSON.stringify(settings) ===
            JSON.stringify(automation?.settings ?? miraDefaultChatSettings)
                ? {}
                : { settings }),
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
        <Modal
            icon={CalendarClock}
            title={automation ? "Edit automation" : "New automation"}
            onClose={onClose}
            size="wide"
            dismissible={!save.isPending}
        >
            <form
                className="flex flex-col gap-4"
                onSubmit={(event) => {
                    event.preventDefault();
                    if (save.isPending) return;
                    void save
                        .mutateAsync(undefined)
                        .then(onClose)
                        .catch(() => {});
                }}
            >
                {!automation && (
                    <Fieldset legend="Automation type">
                        <Select
                            label="Automation type"
                            value={report ? "report" : "custom"}
                            options={[
                                { value: "custom", label: "Custom" },
                                { value: "report", label: "Update report" },
                            ]}
                            disabled={
                                schedule.kind === "event" &&
                                schedule.event === "chat_idle"
                            }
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
                <MarkdownField
                    label="Instructions"
                    required
                    maxLength={32_000}
                    value={prompt}
                    onChange={setPrompt}
                />
                <Fieldset legend="Schedule">
                    <Select
                        label="Schedule type"
                        value={schedule.kind}
                        options={[
                            { value: "daily", label: "Daily" },
                            { value: "interval", label: "Interval" },
                            { value: "cron", label: "Cron" },
                            { value: "once", label: "Once" },
                            { value: "event", label: "Event" },
                        ]}
                        onChange={(kind) => {
                            if (kind === "daily") setSchedule({ kind, time: "07:30" });
                            else if (kind === "interval")
                                setSchedule({ kind, intervalSeconds: 1800 });
                            else if (kind === "cron")
                                setSchedule({ kind, expression: "30 9,18 * * *" });
                            else if (kind === "once") {
                                const value = dateTimePickerValue(Date.now() + 3_600_000);
                                setOnce(value);
                                setSchedule({ kind, at: value.date.toISOString() });
                            } else setSchedule({ kind, event: "task_due" });
                        }}
                    />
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
                                ...(agentMailAvailable || schedule.event === "agentmail"
                                    ? [
                                          {
                                              value: "agentmail" as const,
                                              label: "AgentMail message",
                                          },
                                      ]
                                    : []),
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
                            onChange={(event) => setSchedule({ kind: "event", event })}
                        />
                    </Fieldset>
                )}
                <Fieldset legend="Notifications">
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
                    <p className="text-sm text-primary-400">
                        Reports stay in the dashboard. Silent also suppresses this
                        automation&apos;s failure notifications.
                    </p>
                </Fieldset>
                <WorkSettings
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
                        models={models.data?.models ?? []}
                        fresh={models.isSuccess && models.data.fresh}
                        disabled={save.isPending}
                    />

                    <RecallSettings
                        settings={settings}
                        onChange={setSettings}
                        disabled={save.isPending}
                        restricted={automation?.kind === "improvement"}
                    />
                </WorkSettings>
                <FormField label="Maximum run time in seconds">
                    <Input
                        required
                        type="number"
                        min={30}
                        max={3600}
                        value={budget}
                        onChange={(event) => setBudget(event.target.value)}
                    />
                </FormField>
                <EditorActions
                    label="Save automation"
                    onClose={onClose}
                    pending={save.isPending}
                    disabled={!title.trim() || !prompt.trim()}
                    error={save.error}
                />
            </form>
        </Modal>
    );
}
