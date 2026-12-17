import type { MiraChatSettings } from "@homelab/contracts/mira";
import {
    ActionGroup,
    ActivityPanel,
    Button,
    ErrorNotice,
    Inspector,
    QueryStatus,
    Switch,
} from "@homelab/ui";
import { CircleX, Cpu, Save } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AgentField } from "./AgentField";
import type { ChatDisplaySettings } from "./chatDisplay";
import { FallbackModel } from "./FallbackModel";
import { FlowField } from "./FlowField";
import { inheritedModel } from "./modelChoices";
import { ModelSettings } from "./ModelSettings";
import { RecallSettings } from "./RecallSettings";
import type { WorkChoices } from "./useWorkChoices";
import type { MiraVoiceConnection } from "./voiceConnection";
import { VoiceSettings } from "./VoiceSettings";

/**
 * Edit conversation preferences using the runtime's advertised model capabilities. The
 * header's popover holds the conversation's model choices; the complete dialog its agent,
 * voice, context and display. Shared defaults live in Settings.
 * @returns The model form for the header popover or the complete chat settings dialog.
 */
export function ChatSettings({
    destination,
    settings,
    choices,
    onClose,
    ...options
}: {
    readonly destination:
        | { id: string; version: number }
        | { saveDraft: (settings: MiraChatSettings) => void };
    readonly settings: MiraChatSettings;
    readonly choices: WorkChoices;
    readonly onClose: () => void;
} & (
    | { readonly modelOnly: true }
    | {
          readonly modelOnly?: false;
          /** A new thread always starts with the channel leader. */
          readonly channelThread?: boolean;
          readonly voice: MiraVoiceConnection;
          readonly display: ChatDisplaySettings;
          readonly onDisplayChange: (display: ChatDisplaySettings) => void;
      }
)) {
    const [original] = useState({ settings, destination });
    const [draft, setDraft] = useState(settings);
    const { agents, catalog, models, fresh } = choices;
    const modelChanged =
        draft.model !== original.settings.model ||
        draft.effort !== original.settings.effort ||
        draft.serviceTier !== original.settings.serviceTier;
    const agent = agents.data?.find((entry) => entry.id === draft.agent);
    const selectedId = inheritedModel(draft, agent, catalog.data).model;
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
            className={
                options.modelOnly ? "grid grid-cols-1 gap-3" : "grid grid-cols-1 gap-4"
            }
            onSubmit={(event) => {
                event.preventDefault();
                if (!canSave || save.isPending) return;
                const { destination: target } = original;
                if ("saveDraft" in target) {
                    target.saveDraft(draft);
                    onClose();
                    return;
                }
                void save
                    .mutateAsync(target)
                    .then(onClose)
                    .catch(() => {});
            }}
        >
            {(!options.modelOnly || draft.agent) && (
                <QueryStatus query={agents} label="Loading agents…" source="Agents" />
            )}
            {options.modelOnly ? (
                <>
                    <ModelSettings
                        draft={draft}
                        setDraft={setDraft}
                        choices={choices}
                        disabled={save.isPending}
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
                        choices={choices}
                        disabled={save.isPending}
                    />
                </>
            ) : (
                <>
                    {options.channelThread ? (
                        <p className="text-sm wrap-anywhere text-primary-300">
                            Channel leader ·{" "}
                            {draft.agent ? (agent?.name ?? "Agent unavailable") : "Mira"}
                        </p>
                    ) : (
                        <AgentField
                            choices={choices}
                            scope="Conversation"
                            settings={draft}
                            onChange={setDraft}
                            disabled={save.isPending}
                        />
                    )}
                    <FlowField
                        agents={agents.data}
                        agent={draft.agent}
                        value={draft.flow}
                        disabled={save.isPending}
                        onChange={(flow) => {
                            const { flow: _, ...rest } = draft;
                            setDraft(flow ? { ...rest, flow } : rest);
                        }}
                    />
                    <VoiceSettings voice={options.voice} />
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
            <ActivityPanel title="Model for this chat" icon={Cpu} onClose={onClose}>
                {form}
            </ActivityPanel>
        );
    return (
        <Inspector
            editor
            returnTo="chat"
            title="Chat settings"
            onClose={onClose}
            dismissible={!save.isPending}
        >
            {form}
        </Inspector>
    );
}
