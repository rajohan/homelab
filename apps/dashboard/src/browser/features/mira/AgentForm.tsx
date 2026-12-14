import type { MiraAgentProfile } from "@homelab/contracts/mira";
import {
    Badge,
    ErrorNotice,
    FormField,
    Input,
    Modal,
    Notice,
    Select,
    Switch,
    Textarea,
} from "@homelab/ui";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AgentPictureField, type PictureChoice } from "./AgentPictureField";
import { EditorActions } from "./EditorActions";
import { FallbackModel } from "./FallbackModel";
import { compatibleEffort, modelOptions, thinkingOptions } from "./modelChoices";
import { useChatModels } from "./useChatModels";

/**
 * The fields of a specialist agent: its title and picture, what it is for, how it works
 * and the model it runs on.
 * @returns A version-checked form using shared form controls.
 */
export function AgentForm({
    agent: latest,
    onClose,
}: {
    readonly agent?: MiraAgentProfile | undefined;
    readonly onClose: () => void;
}) {
    const modelButton = useRef<HTMLButtonElement>(null);
    // A background refresh must never pair an older draft with a newer version.
    const [agent] = useState(latest);
    const changed = latest?.version !== agent?.version || latest?.id !== agent?.id;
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
    const save = useOperation((_: void, signal) =>
        api.mira.agents.save.mutate(
            {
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
            },
            { signal }
        )
    );
    const canSave =
        !changed &&
        !!name.trim() &&
        !!role.trim() &&
        !!instructions.trim() &&
        !(modelChanged && model && !fresh);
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
                    if (!canSave || save.isPending) return;
                    void save
                        .mutateAsync(undefined)
                        .then(onClose)
                        .catch(() => {});
                }}
            >
                <FormField label="Name">
                    <Input
                        value={name}
                        disabled={save.isPending}
                        onChange={(event) => setName(event.target.value)}
                        required
                        maxLength={32}
                    />
                </FormField>
                <FormField label="Title">
                    <Input
                        value={title}
                        disabled={save.isPending}
                        onChange={(event) => setTitle(event.target.value)}
                        maxLength={40}
                    />
                </FormField>
                <AgentPictureField
                    agent={agent?.id}
                    name={name}
                    title={title}
                    value={picture}
                    disabled={save.isPending}
                    onChange={setPicture}
                />
                <FormField label="Role">
                    <Input
                        value={role}
                        disabled={save.isPending}
                        onChange={(event) => setRole(event.target.value)}
                        required
                        maxLength={200}
                    />
                </FormField>
                <FormField label="Instructions">
                    <Textarea
                        value={instructions}
                        disabled={save.isPending}
                        onChange={(event) => setInstructions(event.target.value)}
                        required
                        rows={10}
                        maxLength={8000}
                    />
                </FormField>
                {catalog.error && <ErrorNotice error={catalog.error} />}
                <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                    <FormField
                        label={
                            <span className="inline-flex flex-wrap items-center gap-2">
                                Model{" "}
                                {catalog.isSuccess && !fresh && (
                                    <Badge tone="warning">Mira offline</Badge>
                                )}
                            </span>
                        }
                    >
                        <Select
                            triggerRef={modelButton}
                            label="Agent model"
                            value={model ?? ""}
                            disabled={!fresh || save.isPending}
                            options={modelOptions(models, model, {
                                value: "",
                                label: "Inherit model",
                            })}
                            onChange={(next) => {
                                const entry = models.find((item) => item.model === next);
                                setModel(next || null);
                                setEffort(compatibleEffort(entry, effort));
                            }}
                        />
                    </FormField>
                    {selected &&
                        (selected.supportedReasoningEfforts.length > 0 || !!effort) && (
                            <FormField label="Thinking">
                                <Select
                                    returnFocusRef={modelButton}
                                    label="Agent thinking level"
                                    value={effort ?? ""}
                                    disabled={!fresh || save.isPending}
                                    options={thinkingOptions(selected, effort)}
                                    onChange={(next) => setEffort(next || null)}
                                />
                            </FormField>
                        )}
                </div>
                <FallbackModel
                    owner="agent"
                    value={fallbackModels}
                    onChange={setFallbackModels}
                    models={models}
                    fresh={fresh}
                    disabled={save.isPending}
                />
                <div className="space-y-3">
                    <Switch
                        label="Let delegated work edit tasks, calendars and reports"
                        checked={changes}
                        disabled={save.isPending}
                        onChange={setChanges}
                    />
                    <Switch
                        label="Let delegated work edit code"
                        checked={code}
                        disabled={save.isPending}
                        onChange={setCode}
                    />
                </div>
                {changed && !save.isPending && (
                    <Notice tone="warning">
                        This agent changed elsewhere. Copy any edits you want to keep,
                        then reopen the agent to see the latest version.
                    </Notice>
                )}
                <EditorActions
                    label="Save agent"
                    onClose={onClose}
                    pending={save.isPending}
                    disabled={!canSave}
                    error={save.error}
                />
            </form>
        </Modal>
    );
}
