import type { MiraAgentProfile } from "@homelab/contracts/mira";
import {
    ActionGroup,
    Button,
    Checkbox,
    ErrorNotice,
    FormField,
    Input,
    Modal,
    Select,
    Textarea,
} from "@homelab/ui";
import { Ban, Save } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AgentPictureField, type PictureChoice } from "./AgentPictureField";
import { AgentTitleField } from "./AgentTitleField";
import { FallbackModels } from "./FallbackModels";
import { useChatModels } from "./useChatModels";

/**
 * The fields of a specialist agent: its title and picture, what it is for, how it works
 * and the model it runs on.
 * @returns A version-checked form using shared form controls.
 */
export function AgentForm({
    agent,
    onClose,
}: {
    readonly agent?: MiraAgentProfile | undefined;
    readonly onClose: () => void;
}) {
    const [name, setName] = useState(agent?.name ?? "");
    const [role, setRole] = useState(agent?.role ?? "");
    const [instructions, setInstructions] = useState(agent?.instructions ?? "");
    const [model, setModel] = useState(agent?.model ?? null);
    const [effort, setEffort] = useState(agent?.effort ?? null);
    const [fallbackModels, setFallbackModels] = useState<string[]>(
        agent?.fallbackModels ?? []
    );
    const [changes, setChanges] = useState(agent?.changes ?? false);
    const [code, setCode] = useState(agent?.code ?? false);
    const [title, setTitle] = useState(agent?.title ?? "");
    const [picture, setPicture] = useState<PictureChoice>({
        color: agent?.color ?? null,
        icon: agent?.icon ?? null,
    });
    const catalog = useChatModels();
    const models = catalog.data?.models ?? [];
    const fresh = !catalog.isError && !!catalog.data?.fresh;
    const selected = models.find((entry) => entry.model === model);
    const modelChanged =
        model !== (agent?.model ?? null) || effort !== (agent?.effort ?? null);
    const save = useOperation(() =>
        api.mira.agents.save.mutate({
            ...(agent ? { id: agent.id, version: agent.version } : {}),
            name,
            role,
            instructions,
            model,
            effort,
            fallbackModels,
            changes,
            code,
            ...(title.trim() && { title: title.trim() }),
            ...(picture.color && { color: picture.color }),
            ...(picture.icon && { icon: picture.icon }),
        })
    );
    const modelOptions = [
        { value: "", label: "The conversation's model" },
        ...models.map((entry) => ({
            value: entry.model,
            label: entry.displayName || entry.model,
        })),
    ];
    if (model && !selected)
        modelOptions.push({ value: model, label: `${model} (unavailable)` });
    return (
        <Modal
            title={agent ? "Edit agent" : "New agent"}
            onClose={onClose}
            dismissible={!save.isPending}
        >
            <form
                className="space-y-4"
                onSubmit={(event) => {
                    event.preventDefault();
                    void save
                        .mutateAsync(undefined)
                        .then(onClose)
                        .catch(() => {});
                }}
            >
                <FormField label="Name" description="One word, such as Researcher.">
                    <Input
                        value={name}
                        onChange={(event) => setName(event.target.value)}
                        required
                        maxLength={32}
                    />
                </FormField>
                <AgentTitleField
                    value={title}
                    disabled={save.isPending}
                    onChange={setTitle}
                />
                <AgentPictureField
                    agent={agent?.id}
                    value={picture}
                    disabled={save.isPending}
                    onChange={setPicture}
                />
                <FormField label="Role" description="One line on what the agent is for.">
                    <Input
                        value={role}
                        onChange={(event) => setRole(event.target.value)}
                        required
                        maxLength={200}
                    />
                </FormField>
                <FormField
                    label="Instructions"
                    description="How the agent works. Added to Mira's own instructions; it cannot widen what Mira is permitted to do."
                >
                    <Textarea
                        value={instructions}
                        onChange={(event) => setInstructions(event.target.value)}
                        required
                        rows={10}
                        maxLength={8000}
                    />
                </FormField>
                {!fresh && (
                    <p className="text-sm text-primary-300">
                        Reconnect Mira to change the model of an agent.
                    </p>
                )}
                <div className="grid gap-4 sm:grid-cols-2">
                    <FormField label="Model">
                        <Select
                            label="Agent model"
                            value={model ?? ""}
                            disabled={!fresh || save.isPending}
                            options={modelOptions}
                            onChange={(next) => {
                                const entry = models.find((item) => item.model === next);
                                setModel(next || null);
                                setEffort(
                                    entry?.supportedReasoningEfforts.some(
                                        (item) => item.reasoningEffort === effort
                                    )
                                        ? effort
                                        : null
                                );
                            }}
                        />
                    </FormField>
                    {selected && selected.supportedReasoningEfforts.length > 0 && (
                        <FormField label="Thinking">
                            <Select
                                label="Agent thinking level"
                                value={effort ?? ""}
                                disabled={!fresh || save.isPending}
                                options={[
                                    {
                                        value: "",
                                        label: selected.defaultReasoningEffort
                                            ? `Default (${selected.defaultReasoningEffort})`
                                            : "Default",
                                    },
                                    ...selected.supportedReasoningEfforts.map(
                                        (entry) => ({
                                            value: entry.reasoningEffort,
                                            label:
                                                entry.reasoningEffort
                                                    .charAt(0)
                                                    .toUpperCase() +
                                                entry.reasoningEffort.slice(1),
                                        })
                                    ),
                                ]}
                                onChange={(next) => setEffort(next || null)}
                            />
                        </FormField>
                    )}
                </div>
                <FallbackModels
                    owner="agent"
                    value={fallbackModels}
                    onChange={setFallbackModels}
                    models={models}
                    fresh={fresh}
                    disabled={save.isPending}
                />
                <div className="flex items-start gap-3 text-sm">
                    <Checkbox
                        checked={changes}
                        disabled={save.isPending}
                        onChange={setChanges}
                        label="Let delegated work change things"
                    />
                    <span>
                        Let delegated work change things
                        <span className="block text-primary-300">
                            When Mira delegates to this agent it may create and update
                            tasks, appointments and reports. Publishing, sending and
                            approvals stay with Mira.
                        </span>
                    </span>
                </div>
                <div className="flex items-start gap-3 text-sm">
                    <Checkbox
                        checked={code}
                        disabled={save.isPending}
                        onChange={setCode}
                        label="Let delegated work edit code"
                    />
                    <span>
                        Let delegated work edit code
                        <span className="block text-primary-300">
                            When Mira delegates to this agent it may run commands and edit
                            files in the code workspace Mira has open. Mira reviews and
                            publishes the result.
                        </span>
                    </span>
                </div>
                {save.error && <ErrorNotice error={save.error} />}
                <ActionGroup>
                    <Button
                        icon={Ban}
                        variant="secondary"
                        disabled={save.isPending}
                        onClick={onClose}
                    >
                        Cancel
                    </Button>
                    <Button
                        icon={Save}
                        type="submit"
                        busy={save.isPending}
                        disabled={
                            !name.trim() ||
                            !role.trim() ||
                            !instructions.trim() ||
                            (modelChanged && !!model && !fresh)
                        }
                    >
                        Save agent
                    </Button>
                </ActionGroup>
            </form>
        </Modal>
    );
}
