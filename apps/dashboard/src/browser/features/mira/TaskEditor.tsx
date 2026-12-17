import { taskFields } from "@homelab/contracts/generated/tools";
import {
    type MiraChatSettings,
    miraDefaultChatSettings,
    type MiraTask,
    type MiraTaskInput,
} from "@homelab/contracts/mira";
import {
    ConfirmDialog,
    DateTimePicker,
    dateTimePickerDefault,
    dateTimePickerTimestamp,
    Fieldset,
    FormField,
    Input,
    Modal,
    QueryStatus,
    Select,
    Switch,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ListTodo } from "lucide-react";
import { useId, useState } from "react";

import { api } from "../../api/client";
import { EditorActions } from "../operations/EditorActions";
import { useOperation } from "../operations/useOperation";
import { namedAgent } from "./agentAppearance";
import { AgentLabel } from "./AgentLabel";
import { DashboardMarkdownField } from "./DashboardMarkdownField";
import { FallbackModel } from "./FallbackModel";
import { hasWorkChoices, workSummary } from "./modelChoices";
import { useWorkChoices } from "./useWorkChoices";
import { WorkSettings } from "./WorkSettings";

// Tools can save commas or line breaks in a single label. Quote only those
// labels that cannot round-trip through the ordinary comma-separated field.
function displayLabel(label: string) {
    return /[",\r\n]/.test(label) ? JSON.stringify(label) : label;
}

function parseLabels(text: string) {
    const labels: string[] = [];
    const field = /(?:\s*("(?:[^"\\]|\\.)*")\s*|([^,]*))(?:,|$)/y;
    while (field.lastIndex < text.length) {
        const match = field.exec(text);
        if (!match) return null;
        const value = (match[1] ?? match[2]!).trim();
        if (!value) continue;
        if (value.startsWith('"')) {
            try {
                const label = (JSON.parse(value) as string).trim();
                if (label) labels.push(label);
            } catch {
                return null;
            }
        } else labels.push(value);
    }
    return labels;
}

/**
 * Create or edit a task using shared fields and explicit completion criteria.
 * @returns A viewport-bounded editor with optimistic concurrency on saved changes.
 */
export function TaskEditor({
    seed,
    task,
    onClose,
}: {
    readonly task?: MiraTask | undefined;
    readonly seed?: Pick<MiraTaskInput, "title" | "description" | "completionCriteria">;
    readonly onClose: () => void;
}) {
    // Text already in a task that Mira or an automation has written is not the operator's.
    const externalImages = task && task.operatorAuthored !== true ? "ask" : "show";
    const [value, setValue] = useState<Omit<MiraTaskInput, "labels" | "dueAt">>(() =>
        task
            ? {
                  title: task.title,
                  autoStart: task.autoStart ?? false,
                  fallbackModels: task.fallbackModels,
                  description: task.description,
                  status: task.status,
                  assignee: task.assignee,
                  priority: task.priority,
                  completionCriteria: task.completionCriteria,
                  conversationId: task.conversationId,
              }
            : {
                  title: seed?.title ?? "",
                  autoStart: false,
                  fallbackModels: [],
                  description: seed?.description ?? "",
                  status: "todo",
                  assignee: "mira",
                  priority: "normal",
                  completionCriteria: seed?.completionCriteria ?? "",
                  conversationId: null,
              }
    );
    const choices = useWorkChoices(value.assignee === "mira" || Boolean(task?.agentName));
    const { agents, catalog } = choices;
    const [settings, setSettings] = useState<MiraChatSettings>(miraDefaultChatSettings);
    const choose = value.assignee === "mira" && !value.conversationId;
    // A task works in its linked conversation, whose fallback model and agent come
    // before Mira's when the task chooses none.
    const linked = useQuery({
        queryKey: ["operations", "mira", "conversation-settings", value.conversationId],
        queryFn: ({ signal }) =>
            api.mira.conversations.read.query(
                { id: value.conversationId ?? "" },
                { signal }
            ),
        enabled: !!value.conversationId && value.assignee === "mira",
        select: (transcript) => transcript.conversation.settings,
    });
    const [labelText, setLabelText] = useState(
        () => task?.labels.map(displayLabel).join(", ") ?? ""
    );
    const labels = parseLabels(labelText);
    const limits = taskFields.labels;
    let labelError: string | undefined;
    if (!labels) labelError = "Check the quotation marks in the labels.";
    else if (labels.length > limits.maxItems)
        labelError = `Use at most ${limits.maxItems} labels.`;
    else if (labels.some((label) => label.length > limits.items.maxLength))
        labelError = `Use at most ${limits.items.maxLength} characters per label.`;
    const [hasDue, setHasDue] = useState(Boolean(task?.dueAt));
    const [due, setDue] = useState(() =>
        dateTimePickerDefault(task?.dueAt, Date.now() + 86_400_000)
    );
    const dueAt = hasDue ? dateTimePickerTimestamp(due) : null;
    const invalidDue = dueAt !== null && !Number.isFinite(dueAt);
    const invalid =
        !value.title.trim() ||
        !!labelError ||
        invalidDue ||
        value.description.length > taskFields.description.maxLength ||
        value.completionCriteria.length > taskFields.completionCriteria.maxLength;
    const form = useId();
    const draft = {
        value,
        labelText,
        due: hasDue ? due : null,
        settings: choose ? settings : null,
    };
    const [initial] = useState(draft);
    const [discarding, setDiscarding] = useState(false);
    function dismiss() {
        if (JSON.stringify(initial) === JSON.stringify(draft)) onClose();
        else setDiscarding(true);
    }
    const save = useOperation((input: MiraTaskInput) =>
        task
            ? api.mira.tasks.update.mutate({
                  ...input,
                  id: task.id,
                  version: task.version,
              })
            : api.mira.tasks.create.mutate(input)
    );
    const fallback = (
        <FallbackModel
            agent={choose ? settings.agent : linked.data?.agent}
            conversation={linked.data?.fallbackModels}
            value={value.fallbackModels ?? []}
            onChange={(fallbackModels) => setValue({ ...value, fallbackModels })}
            choices={choices}
            disabled={save.isPending}
        />
    );
    return (
        <>
            <Modal
                size="side"
                icon={ListTodo}
                title={task ? `Edit task #${task.number}` : "New task"}
                onClose={dismiss}
                dismissible={!save.isPending}
                footer={
                    <EditorActions
                        label="Save task"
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
                    className="@container/task-form flex min-w-0 flex-col gap-4"
                    onSubmit={(event) => {
                        event.preventDefault();
                        if (save.isPending || discarding || invalid || !labels) return;
                        void save
                            .mutateAsync({
                                ...value,
                                ...(choose && hasWorkChoices(settings)
                                    ? { startSettings: settings }
                                    : {}),
                                labels,
                                dueAt:
                                    dueAt === null ? null : new Date(dueAt).toISOString(),
                            })
                            .then(onClose)
                            .catch(() => {});
                    }}
                >
                    <FormField label="Title">
                        <Input
                            data-autofocus
                            required
                            maxLength={taskFields.title.maxLength}
                            value={value.title}
                            onChange={(event) =>
                                setValue({ ...value, title: event.target.value })
                            }
                        />
                    </FormField>
                    <DashboardMarkdownField
                        label="Description"
                        externalImages={externalImages}
                        value={value.description}
                        maxLength={taskFields.description.maxLength}
                        onChange={(description) => setValue({ ...value, description })}
                    />
                    <DashboardMarkdownField
                        label="Completion criteria"
                        externalImages={externalImages}
                        value={value.completionCriteria}
                        maxLength={taskFields.completionCriteria.maxLength}
                        onChange={(completionCriteria) =>
                            setValue({ ...value, completionCriteria })
                        }
                        placeholder="What must be true before this task is done?"
                    />
                    <div className="grid gap-4 @min-[29rem]/task-form:grid-cols-3">
                        <Fieldset legend="Status">
                            <Select
                                label="Task status"
                                value={value.status}
                                options={[
                                    { value: "todo", label: "To do" },
                                    { value: "in_progress", label: "In progress" },
                                    { value: "blocked", label: "Blocked" },
                                    { value: "done", label: "Done" },
                                ]}
                                onChange={(status) => setValue({ ...value, status })}
                            />
                        </Fieldset>
                        <Fieldset legend="Assigned to">
                            <Select
                                label="Task assignee"
                                value={value.assignee}
                                options={[
                                    {
                                        value: "mira",
                                        label: task?.agentName ? (
                                            <AgentLabel
                                                agent={namedAgent(
                                                    task.agentName,
                                                    agents.data
                                                )}
                                            >
                                                {task.agentName}
                                            </AgentLabel>
                                        ) : (
                                            "Agent"
                                        ),
                                    },
                                    {
                                        value: "operator",
                                        label: (
                                            <AgentLabel agent="operator">You</AgentLabel>
                                        ),
                                    },
                                ]}
                                onChange={(assignee) => setValue({ ...value, assignee })}
                            />
                        </Fieldset>
                        <Fieldset legend="Priority">
                            <Select
                                label="Task priority"
                                value={value.priority}
                                options={[
                                    { value: "low", label: "Low" },
                                    { value: "normal", label: "Normal" },
                                    { value: "high", label: "High" },
                                    { value: "urgent", label: "Urgent" },
                                ]}
                                onChange={(priority) => setValue({ ...value, priority })}
                            />
                        </Fieldset>
                    </div>
                    <FormField label="Start work">
                        <Select
                            label="Task start mode"
                            value={value.autoStart ? "automatic" : "manual"}
                            options={[
                                { value: "manual", label: "Run manually" },
                                { value: "automatic", label: "Start automatically" },
                            ]}
                            onChange={(mode) =>
                                setValue({ ...value, autoStart: mode === "automatic" })
                            }
                        />
                    </FormField>
                    {choose ? (
                        <WorkSettings
                            choices={choices}
                            scope="Task"
                            settings={settings}
                            onChange={setSettings}
                            disabled={save.isPending}
                            fallback={!!value.fallbackModels?.length}
                        >
                            {fallback}
                        </WorkSettings>
                    ) : (
                        value.assignee === "mira" && (
                            <>
                                {linked.data && (
                                    <p className="text-sm wrap-anywhere text-primary-300">
                                        Linked chat ·{" "}
                                        {workSummary(
                                            linked.data,
                                            agents.data,
                                            catalog.data
                                        )}
                                        . Change the agent and model in that chat.
                                    </p>
                                )}
                                <QueryStatus
                                    query={linked}
                                    label="Loading linked chat…"
                                    source="Linked chat"
                                />
                                <QueryStatus
                                    query={catalog}
                                    label="Loading models…"
                                    source="Models"
                                />
                                <QueryStatus
                                    query={agents}
                                    label="Loading agents…"
                                    source="Agents"
                                />
                                {fallback}
                            </>
                        )
                    )}
                    <FormField label="Labels, separated by commas" error={labelError}>
                        <Input
                            value={labelText}
                            onChange={(event) => setLabelText(event.target.value)}
                        />
                    </FormField>
                    <Switch label="Due date" checked={hasDue} onChange={setHasDue} />
                    {hasDue && (
                        <DateTimePicker
                            label="Due at"
                            hideLabel
                            value={due}
                            onChange={setDue}
                            error={
                                invalidDue
                                    ? "Choose a valid local date and time."
                                    : undefined
                            }
                        />
                    )}
                </form>
            </Modal>
            {discarding && (
                <ConfirmDialog
                    title="Discard changes?"
                    description="Your changes to this task have not been saved."
                    confirmLabel="Discard"
                    onClose={() => setDiscarding(false)}
                    onConfirm={onClose}
                />
            )}
        </>
    );
}
