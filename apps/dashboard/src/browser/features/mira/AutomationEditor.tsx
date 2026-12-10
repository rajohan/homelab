import {
    type MiraAutomation,
    type MiraChatSettings,
    miraDefaultChatSettings,
    type MiraSchedule,
} from "@homelab/contracts/mira";
import {
    ActionGroup,
    Button,
    DateTimePicker,
    dateTimePickerTimestamp,
    dateTimePickerValue,
    ErrorNotice,
    Fieldset,
    FormField,
    Input,
    MarkdownField,
    Modal,
    Select,
    TimePicker,
} from "@homelab/ui";
import { Ban, CalendarClock, Save } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { FallbackModels } from "./FallbackModels";
import { ModelSettings } from "./ModelSettings";
import { RecallSettings } from "./RecallSettings";
import { useChatModels } from "./useChatModels";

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
    const [once, setOnce] = useState(() =>
        dateTimePickerValue(
            automation?.schedule.kind === "once"
                ? automation.schedule.at
                : Date.now() + 3_600_000
        )
    );
    const [budget, setBudget] = useState(String(automation?.budgetSeconds ?? 900));
    const save = useOperation(() => {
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
                schedule.kind === "once"
                    ? {
                          kind: "once" as const,
                          at: new Date(dateTimePickerTimestamp(once)).toISOString(),
                      }
                    : schedule,
            budgetSeconds: Number(budget),
            // A conversation review reads the conversation, which only a memory
            // automation may do.
            kind:
                schedule.kind === "event" && schedule.event === "chat_idle"
                    ? ("memory" as const)
                    : (automation?.kind ?? ("custom" as const)),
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
                    void save
                        .mutateAsync(undefined)
                        .then(onClose)
                        .catch(() => {});
                }}
            >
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
                <Fieldset legend="Model">
                    <ModelSettings
                        draft={settings}
                        setDraft={setSettings}
                        models={models.data?.models ?? []}
                        defaultModel={models.data?.defaultModel ?? null}
                        fresh={models.data?.fresh === true}
                        disabled={save.isPending}
                        label="Automation model"
                    />
                    <FallbackModels
                        value={fallbackModels}
                        onChange={setFallbackModels}
                        models={models.data?.models ?? []}
                        fresh={models.data?.fresh === true}
                        disabled={save.isPending}
                    />
                    {models.error && <ErrorNotice error={models.error} />}
                </Fieldset>
                <RecallSettings
                    settings={settings}
                    onChange={setSettings}
                    disabled={save.isPending}
                    restricted={automation?.kind === "improvement"}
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
                            else if (kind === "once")
                                setSchedule({
                                    kind,
                                    at: new Date(Date.now() + 3_600_000).toISOString(),
                                });
                            else setSchedule({ kind, event: "task_due" });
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
                    <FormField label="Interval in minutes">
                        <Input
                            type="number"
                            min={1}
                            max={43_200}
                            value={schedule.intervalSeconds / 60}
                            onChange={(event) =>
                                setSchedule({
                                    kind: "interval",
                                    intervalSeconds: Number(event.target.value) * 60,
                                })
                            }
                        />
                    </FormField>
                )}
                {schedule.kind === "cron" && (
                    <FormField label="Five-field cron · Europe/Oslo">
                        <Input
                            value={schedule.expression}
                            maxLength={200}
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
                    <DateTimePicker label="Run at" value={once} onChange={setOnce} />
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
                                ...(!automation ||
                                automation.kind === "custom" ||
                                automation.kind === "memory"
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
                            { value: "changes", label: "When recorded state changes" },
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
                {save.error && <ErrorNotice error={save.error} />}
                <ActionGroup>
                    <Button
                        icon={Ban}
                        variant="secondary"
                        onClick={onClose}
                        disabled={save.isPending}
                    >
                        Cancel
                    </Button>
                    <Button
                        icon={Save}
                        type="submit"
                        busy={save.isPending}
                        disabled={!title.trim() || !prompt.trim()}
                    >
                        Save automation
                    </Button>
                </ActionGroup>
            </form>
        </Modal>
    );
}
