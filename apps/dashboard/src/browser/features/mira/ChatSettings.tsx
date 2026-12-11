import type { MiraChatSettings, MiraModel } from "@homelab/contracts/mira";
import {
    ActionGroup,
    ActivityPanel,
    Button,
    ErrorNotice,
    FormField,
    Modal,
    Select,
    Switch,
} from "@homelab/ui";
import { CircleX, Cpu, Save } from "lucide-react";
import { type ReactNode, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MIRA } from "./agentAppearance";
import { AgentLabel } from "./AgentLabel";
import type { ChatDisplaySettings } from "./chatDisplay";
import { FallbackModel } from "./FallbackModel";
import { type MiraDefaultChoice, MiraDefaults } from "./MiraDefaults";
import { inheritedModel } from "./modelChoices";
import { ModelSettings } from "./ModelSettings";
import { RecallSettings } from "./RecallSettings";
import { useAgents } from "./useAgents";
import { useChatModels } from "./useChatModels";
import type { MiraVoiceConnection } from "./voiceConnection";
import { VoiceSettings } from "./VoiceSettings";

/**
 * Edit conversation preferences using the runtime's advertised model capabilities. The
 * header's popover holds the conversation's model choices; the complete dialog its agent,
 * voice, context and display, and Mira's defaults, which work uses when it chooses none.
 * @returns The model form for the header popover or the complete chat settings dialog.
 */
export function ChatSettings({
    destination,
    settings,
    models,
    fresh,
    onClose,
    ...options
}: {
    readonly destination:
        | { id: string; version: number }
        | { saveDraft: (settings: MiraChatSettings) => void };
    readonly settings: MiraChatSettings;
    readonly models: MiraModel[];
    readonly fresh: boolean;
    readonly onClose: () => void;
} & (
    | { readonly modelOnly: true }
    | {
          readonly modelOnly?: false;
          readonly voice: MiraVoiceConnection;
          readonly display: ChatDisplaySettings;
          readonly onDisplayChange: (display: ChatDisplaySettings) => void;
      }
)) {
    const [original] = useState({ settings, destination });
    const [draft, setDraft] = useState(settings);
    const agents = useAgents();
    const catalog = useChatModels().data;
    // Mira's defaults, once changed in the complete dialog.
    const [defaultsDraft, setDefaultsDraft] = useState<MiraDefaultChoice>();
    const chosen: MiraDefaultChoice = defaultsDraft ?? {
        model: catalog?.chosenModel ?? null,
        effort: catalog?.chosenEffort ?? null,
        fallbackModels: catalog?.fallbackModels ?? [],
    };
    // The runtime resolves the default model, a model pinned in the deployment winning
    // over Mira's choice, so only a pending change to her choice is worked out here.
    const providerDefault = models.find((model) => model.isDefault)?.model ?? null;
    const defaults = {
        models,
        defaultModel: defaultsDraft
            ? (defaultsDraft.model ?? providerDefault)
            : (catalog?.defaultModel ?? providerDefault),
        chosenModel: chosen.model,
        chosenEffort: chosen.effort,
    };
    const agentOptions: { value: string; label: ReactNode }[] = [
        {
            value: "",
            label: <AgentLabel agent="mira">{MIRA.name}</AgentLabel>,
        },
        ...(agents.data ?? []).map((agent) => ({
            value: agent.id,
            label: (
                <AgentLabel agent={agent}>
                    {agent.name} · {agent.role}
                </AgentLabel>
            ),
        })),
    ];
    if (draft.agent && agents.data && !agents.data.some((a) => a.id === draft.agent))
        agentOptions.push({ value: draft.agent, label: "Deleted agent" });
    const modelChanged =
        draft.model !== original.settings.model ||
        draft.effort !== original.settings.effort ||
        draft.serviceTier !== original.settings.serviceTier;
    const selectedId = inheritedModel(
        draft,
        agents.data?.find((agent) => agent.id === draft.agent),
        defaults
    ).model;
    const selected = models.find((model) => model.model === selectedId);
    const supported =
        selected &&
        (!draft.effort ||
            selected.supportedReasoningEfforts.some(
                (entry) => entry.reasoningEffort === draft.effort
            )) &&
        (!draft.serviceTier ||
            selected.serviceTiers.some((entry) => entry.id === draft.serviceTier));
    // The context limit needs no catalog, so it can change while Mira is offline.
    const limitChanged = draft.contextLimit !== original.settings.contextLimit;
    const fallbackModels = draft.fallbackModels ?? [];
    const fallbacksChanged =
        JSON.stringify(fallbackModels) !==
        JSON.stringify(original.settings.fallbackModels ?? []);
    const canSave =
        (!options.modelOnly || modelChanged || limitChanged || fallbacksChanged) &&
        (!modelChanged || (fresh && supported)) &&
        (!fallbacksChanged || fresh) &&
        (!defaultsDraft || fresh);
    // Mira's defaults are saved first, so the conversation is saved against them.
    const save = useOperation(
        async (target: { id: string; version: number } | undefined, signal) => {
            if (defaultsDraft)
                await api.mira.defaultModel.mutate(
                    {
                        ...defaultsDraft,
                        fallbackModels: [...defaultsDraft.fallbackModels],
                    },
                    { signal }
                );
            if (target)
                await api.mira.conversations.settings.mutate(
                    { ...target, settings: draft },
                    { signal }
                );
        }
    );
    const form = (
        <form
            className="grid grid-cols-1 gap-4"
            onSubmit={(event) => {
                event.preventDefault();
                if (!canSave || save.isPending) return;
                const { destination: target } = original;
                if ("saveDraft" in target && !defaultsDraft) {
                    target.saveDraft(draft);
                    onClose();
                    return;
                }
                void save
                    .mutateAsync("saveDraft" in target ? undefined : target)
                    .then(() => {
                        if ("saveDraft" in target) target.saveDraft(draft);
                        return onClose();
                    })
                    .catch(() => {});
            }}
        >
            {!fresh && (
                <p className="text-sm text-primary-300">
                    {options.modelOnly
                        ? "Reconnect Mira to change model choices."
                        : "Reconnect Mira to change the default models. Other settings remain available."}
                </p>
            )}
            {options.modelOnly ? (
                <>
                    <ModelSettings
                        draft={draft}
                        setDraft={setDraft}
                        models={models}
                        fresh={fresh}
                        disabled={save.isPending}
                        defaults={defaults}
                    />
                    <FallbackModel
                        agent={draft.agent}
                        value={fallbackModels}
                        onChange={(next) => {
                            const { fallbackModels: _, ...rest } = draft;
                            setDraft(
                                next.length > 0 ? { ...rest, fallbackModels: next } : rest
                            );
                        }}
                        models={models}
                        fresh={fresh}
                        disabled={save.isPending}
                    />
                </>
            ) : (
                <>
                    {/* Who answers and how it sounds come first. Dividers set apart Mira's
                        defaults for all work, and the switches for what the chat
                        remembers and shows. */}
                    {agentOptions.length > 1 && (
                        <FormField label="Agent">
                            <Select
                                label="Conversation agent"
                                value={draft.agent ?? ""}
                                disabled={save.isPending}
                                options={agentOptions}
                                onChange={(agent) => {
                                    const { agent: _, ...rest } = draft;
                                    setDraft(agent ? { ...rest, agent } : rest);
                                }}
                            />
                        </FormField>
                    )}
                    <VoiceSettings voice={options.voice} />
                    <div className="border-t border-primary-700 pt-4">
                        <MiraDefaults
                            value={chosen}
                            onChange={setDefaultsDraft}
                            models={models}
                            fresh={fresh}
                            disabled={save.isPending}
                        />
                    </div>
                    <div className="space-y-3 border-t border-primary-700 pt-4">
                        <RecallSettings
                            hideLegend
                            settings={draft}
                            onChange={setDraft}
                            disabled={save.isPending}
                        />
                        <Switch
                            label="Show activity"
                            checked={options.display.showActivity}
                            onChange={(showActivity) =>
                                options.onDisplayChange({
                                    ...options.display,
                                    showActivity,
                                })
                            }
                        />
                        <Switch
                            label="Show files and changes"
                            checked={options.display.showFiles}
                            onChange={(showFiles) =>
                                options.onDisplayChange({ ...options.display, showFiles })
                            }
                        />
                    </div>
                </>
            )}
            {save.error && <ErrorNotice error={save.error} />}
            <ActionGroup>
                <Button
                    icon={CircleX}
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
                    disabled={!canSave}
                >
                    Save settings
                </Button>
            </ActionGroup>
        </form>
    );
    if (options.modelOnly)
        return (
            <ActivityPanel title="Model settings" icon={Cpu} onClose={onClose}>
                {form}
            </ActivityPanel>
        );
    return (
        <Modal title="Chat settings" onClose={onClose} dismissible={!save.isPending}>
            {form}
        </Modal>
    );
}
