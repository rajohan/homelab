import type { MiraAgentProfile } from "@homelab/contracts/mira";
import {
    Badge,
    Fieldset,
    FormField,
    Input,
    Notice,
    QueryStatus,
    Select,
    Switch,
    Textarea,
} from "@homelab/ui";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { RecordEditor } from "../operations/RecordEditor";
import { useOperation } from "../operations/useOperation";
import { AgentPictureField, type PictureChoice } from "./AgentPictureField";
import { FallbackModel } from "./FallbackModel";
import { FlowField } from "./FlowField";
import {
    compatibleEffort,
    inheritedModel,
    keptChoice,
    modelOptions,
    thinkingOptions,
} from "./modelChoices";
import type { WorkChoices } from "./useWorkChoices";

/**
 * The fields of a specialist agent: its title and picture, what it is for, how it works
 * and the model it runs on.
 * @returns A version-checked form using shared form controls.
 */
export function AgentForm({
    choices,
    agent: latest,
    onClose,
}: {
    readonly choices: WorkChoices;
    readonly agent?: MiraAgentProfile | undefined;
    readonly onClose: () => void;
}) {
    const modelButton = useRef<HTMLButtonElement>(null);
    // A background refresh must never pair an older draft with a newer version.
    const [agent] = useState(latest);
    const changed = latest?.version !== agent?.version || latest?.id !== agent?.id;
    const [flowId, setFlowId] = useState(agent?.flowId ?? "");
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
    const { agents, catalog, models, fresh } = choices;
    const selected = models.find((entry) => entry.model === model);
    const inherited = inheritedModel({}, undefined, catalog.data).model;
    const automatic = models.find((entry) => entry.model === inherited);
    const modelChanged =
        model !== (agent?.model ?? null) || effort !== (agent?.effort ?? null);
    const save = useOperation((_: void, signal) =>
        api.mira.agents.save.mutate(
            {
                ...(agent ? { id: agent.id, version: agent.version } : {}),
                ...(flowId && { flowId }),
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
    const fallbackChanged = fallbackModels[0] !== agent?.fallbackModels?.[0];
    const canSave =
        !changed &&
        !!name.trim() &&
        !!role.trim() &&
        !!instructions.trim() &&
        !(
            ((modelChanged && model) || (fallbackChanged && fallbackModels.length > 0)) &&
            !fresh
        );
    const dirty =
        name !== (agent?.name ?? "") ||
        role !== (agent?.role ?? "") ||
        title !== (agent?.title ?? "") ||
        instructions !== (agent?.instructions ?? "") ||
        picture.color !== (agent?.color ?? null) ||
        picture.icon !== (agent?.icon ?? null) ||
        flowId !== (agent?.flowId ?? "") ||
        changes !== (agent?.changes ?? false) ||
        code !== (agent?.code ?? false) ||
        modelChanged ||
        fallbackChanged;
    return (
        <RecordEditor
            kind="agent"
            editing={!!agent}
            dirty={dirty}
            invalid={!canSave}
            error={save.error}
            pending={save.isPending}
            onSave={() => save.mutateAsync(undefined)}
            onClose={onClose}
        >
            <AgentPictureField
                agent={agent?.id}
                name={name}
                title={title}
                value={picture}
                disabled={save.isPending}
                onChange={setPicture}
            />
            <div className="grid min-w-0 gap-4 @min-[32rem]/inspector:grid-cols-2">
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
            </div>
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
                    rows={5}
                    maxLength={8000}
                />
            </FormField>
            <div className="min-w-0 space-y-3 rounded-xl border border-primary-700 bg-surface-card p-3">
                <QueryStatus query={catalog} label="Loading models…" source="Models" />
                <div className="grid grid-cols-1 gap-4 @min-[32rem]/inspector:grid-cols-2">
                    <FormField
                        className="only:col-span-full"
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
                            options={modelOptions(
                                models,
                                model,
                                keptChoice(
                                    automatic?.displayName || inherited || "Unavailable",
                                    "Mira's model"
                                )
                            )}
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
                    choices={choices}
                    disabled={save.isPending}
                />
                {agent && (
                    <FlowField
                        agents={agents.data}
                        profile
                        agent={agent.id}
                        value={flowId}
                        disabled={save.isPending}
                        onChange={setFlowId}
                    />
                )}
            </div>
            <div className="min-w-0 space-y-3 rounded-xl border border-primary-700 bg-surface-card p-3">
                <Fieldset legend="Delegated access">
                    <div className="space-y-3">
                        <Switch
                            label="Tasks, events and reports"
                            description="Create or update tasks and events, and create reports."
                            checked={changes}
                            disabled={save.isPending}
                            onChange={setChanges}
                        />
                        <Switch
                            label="Code edits"
                            description="Edit files in the delegating agent’s open workspace. The delegating agent keeps control of publication."
                            checked={code}
                            disabled={save.isPending}
                            onChange={setCode}
                        />
                    </div>
                </Fieldset>
            </div>
            {changed && !save.isPending && (
                <Notice tone="warning">
                    This agent changed elsewhere. Copy any edits you want to keep, then
                    reopen the agent to see the latest version.
                </Notice>
            )}
        </RecordEditor>
    );
}
