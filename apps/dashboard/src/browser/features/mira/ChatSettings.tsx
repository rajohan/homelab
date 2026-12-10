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
import { Ban, Cpu, Save } from "lucide-react";
import { type ReactNode, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MIRA } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
import type { ChatDisplaySettings } from "./chatDisplay";
import { FallbackModels } from "./FallbackModels";
import { ModelSettings } from "./ModelSettings";
import { RecallSettings } from "./RecallSettings";
import { useAgents } from "./useAgents";
import type { MiraVoiceConnection } from "./voiceConnection";
import { VoiceSettings } from "./VoiceSettings";

/**
 * Edit conversation preferences using the runtime's advertised model capabilities.
 * @returns The quick model form for the header popover or the complete chat settings dialog.
 */
export function ChatSettings({
    destination,
    settings,
    models,
    defaultModel,
    fresh,
    onClose,
    ...options
}: {
    readonly destination:
        | { id: string; version: number }
        | { saveDraft: (settings: MiraChatSettings) => void };
    readonly settings: MiraChatSettings;
    readonly models: MiraModel[];
    readonly defaultModel: string | null;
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
    const agentOptions: { value: string; label: ReactNode }[] = [
        {
            value: "",
            label: (
                <>
                    <AgentPicture
                        agent="mira"
                        size="xs"
                        className="mr-1.5 align-middle"
                    />
                    {MIRA.name}
                </>
            ),
        },
        ...(agents.data ?? []).map((agent) => ({
            value: agent.id,
            label: (
                <>
                    <AgentPicture
                        agent={agent}
                        size="xs"
                        className="mr-1.5 align-middle"
                    />
                    {agent.name} · {agent.role}
                </>
            ),
        })),
    ];
    if (draft.agent && agents.data && !agents.data.some((a) => a.id === draft.agent))
        agentOptions.push({ value: draft.agent, label: "Deleted agent" });
    const modelChanged =
        draft.model !== original.settings.model ||
        draft.effort !== original.settings.effort ||
        draft.serviceTier !== original.settings.serviceTier;
    const selectedId =
        draft.model ?? defaultModel ?? models.find((model) => model.isDefault)?.model;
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
        (!fallbacksChanged || fresh);
    const save = useOperation((target: { id: string; version: number }, signal) =>
        api.mira.conversations.settings.mutate({ ...target, settings: draft }, { signal })
    );
    const form = (
        <form
            className="grid grid-cols-1 gap-4"
            onSubmit={(event) => {
                event.preventDefault();
                if (!canSave || save.isPending) return;
                if ("saveDraft" in original.destination) {
                    original.destination.saveDraft(draft);
                    onClose();
                    return;
                }
                void save
                    .mutateAsync(original.destination)
                    .then(onClose)
                    .catch(() => {});
            }}
        >
            {!fresh && (
                <p className="text-sm text-primary-300">
                    {options.modelOnly
                        ? "Reconnect Mira to change model choices."
                        : "Reconnect Mira to change model choices. Other settings remain available."}
                </p>
            )}
            <ModelSettings
                draft={draft}
                setDraft={setDraft}
                models={models}
                defaultModel={defaultModel}
                fresh={fresh}
                disabled={save.isPending}
            />
            <FallbackModels
                value={fallbackModels}
                onChange={(next) => {
                    const { fallbackModels: _, ...rest } = draft;
                    setDraft(next.length > 0 ? { ...rest, fallbackModels: next } : rest);
                }}
                models={models}
                fresh={fresh}
                disabled={save.isPending}
            />
            {!options.modelOnly && (
                <>
                    {agentOptions.length > 1 && (
                        <FormField
                            label="Agent"
                            description="Who answers in this conversation. An agent's model applies when no model is chosen above, and its fallback models when none are."
                        >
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
                    <RecallSettings
                        hideLegend
                        settings={draft}
                        onChange={setDraft}
                        disabled={save.isPending}
                    />
                    <div className="space-y-3">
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
