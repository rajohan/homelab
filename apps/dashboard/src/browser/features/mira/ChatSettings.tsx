import { FormField, QueryStatus, Select, Switch } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { useIdentityClient } from "../../identity/IdentityClientContext";
import { RecordEditor } from "../operations/RecordEditor";
import { AgentField } from "./AgentField";
import {
    type ChatDisplaySettings,
    readChatDisplay,
    saveChatDisplay,
} from "./chatDisplay";
import { FlowField } from "./FlowField";
import { RecallSettings } from "./RecallSettings";
import { type ChatSettingsProps, useChatSettings } from "./useChatSettings";
import { MiraVoiceConnection } from "./voiceConnection";
import { voiceModels } from "./voiceModels";

/** Edit agent, context and local preferences together before or after the first message.
 * @param props - The selected conversation or draft and any live playback and display controls.
 * @returns An inspector that applies local choices only after a successful save.
 */
export function ChatSettings(
    props: ChatSettingsProps & {
        /** A new thread always starts with the channel leader. */
        readonly channelThread?: boolean;
        readonly live?: {
            readonly voice: MiraVoiceConnection;
            readonly display: ChatDisplaySettings;
            readonly onDisplayChange: (display: ChatDisplaySettings) => void;
        };
    }
) {
    const { choices, onClose, live } = props;
    const { draft, setDraft, original, save, submit } = useChatSettings(props);
    const { agents } = choices;
    const agent = agents.data?.find((entry) => entry.id === draft.agent);
    const identity = useIdentityClient();
    const catalog = useQuery(voiceModels);
    const [player] = useState(
        () =>
            live?.voice ??
            new MiraVoiceConnection(props.destination.id, identity, () => {}, true)
    );
    const [initialModel] = useState(player.snapshot().model);
    const [model, setModel] = useState(initialModel);
    const voiceChanged = model !== initialModel;
    const [initialDisplay] = useState(() => live?.display ?? readChatDisplay());
    const [display, setDisplay] = useState(initialDisplay);
    const displayChanged =
        display.showActivity !== initialDisplay.showActivity ||
        display.showFiles !== initialDisplay.showFiles;
    const settingsChanged =
        (draft.agent ?? "") !== (original.agent ?? "") ||
        (draft.flow ?? "") !== (original.flow ?? "") ||
        (draft.useMemory ?? true) !== (original.useMemory ?? true) ||
        (draft.useKnowledge ?? draft.useMemory ?? true) !==
            (original.useKnowledge ?? original.useMemory ?? true) ||
        (draft.useHistory ?? true) !== (original.useHistory ?? true) ||
        (draft.saveCalls ?? true) !== (original.saveCalls ?? true);
    const dirty = settingsChanged || displayChanged || voiceChanged;
    async function saveSettings() {
        if (settingsChanged) await submit();
        if (displayChanged) {
            saveChatDisplay(display);
            live?.onDisplayChange(display);
        }
        if (voiceChanged) player.saveVoice({ model, voice: player.snapshot().voice });
    }
    return (
        <RecordEditor
            kind="chat"
            title="Chat settings"
            editing
            submitLabel="Save settings"
            dirty={dirty}
            pending={save.isPending}
            invalid={!dirty}
            error={save.error}
            onSave={saveSettings}
            onClose={onClose}
        >
            <QueryStatus query={agents} label="Loading agents…" source="Agents" />
            {props.channelThread ? (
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
            {catalog.data?.configured && (
                <FormField label="Dictation and read-aloud model">
                    <Select
                        value={model}
                        onChange={setModel}
                        options={[
                            ...catalog.data.models.map((id) => ({
                                value: id,
                                label: id,
                            })),
                            ...(catalog.data.models.includes(model)
                                ? []
                                : [
                                      {
                                          value: model,
                                          label: model + " (unavailable)",
                                          disabled: true,
                                      },
                                  ]),
                        ]}
                    />
                </FormField>
            )}
            <div className="space-y-3 border-t border-primary-700 pt-4">
                <RecallSettings
                    hideLegend
                    settings={draft}
                    onChange={setDraft}
                    disabled={save.isPending}
                />
                <Switch
                    label="Save calls as chat messages"
                    checked={draft.saveCalls !== false}
                    disabled={save.isPending}
                    onChange={(saveCalls) => setDraft({ ...draft, saveCalls })}
                />
                <Switch
                    label="Show activity"
                    checked={display.showActivity}
                    onChange={(showActivity) =>
                        setDisplay({
                            ...display,
                            showActivity,
                        })
                    }
                />
                <Switch
                    label="Show files and changes"
                    checked={display.showFiles}
                    onChange={(showFiles) => setDisplay({ ...display, showFiles })}
                />
            </div>
        </RecordEditor>
    );
}
