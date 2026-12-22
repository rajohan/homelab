import { QueryStatus, Switch } from "@homelab/ui";
import { useEffect, useState, useSyncExternalStore } from "react";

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
import { VoiceSettings } from "./VoiceSettings";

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
    // A preview must not reconfigure the active connection or recover its outbox.
    const [preview] = useState(() => {
        const player = new MiraVoiceConnection(
            props.destination.id,
            identity,
            () => {},
            true
        );
        if (live) player.selectVoice(live.voice.snapshot());
        return player;
    });
    useEffect(() => {
        preview.mount();
        return () => preview.destroy();
    }, [preview]);
    const [initialVoice] = useState(preview.snapshot);
    const choice = useSyncExternalStore(preview.subscribe, preview.snapshot);
    const voiceChanged =
        choice.voice !== initialVoice.voice || choice.model !== initialVoice.model;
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
        (draft.useHistory ?? true) !== (original.useHistory ?? true);
    const dirty = settingsChanged || displayChanged || voiceChanged;
    async function saveSettings() {
        if (settingsChanged) await submit();
        if (displayChanged) {
            saveChatDisplay(display);
            live?.onDisplayChange(display);
        }
        if (voiceChanged) (live?.voice ?? preview).saveVoice(choice);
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
            <VoiceSettings voice={preview} />
            <div className="space-y-3 border-t border-primary-700 pt-4">
                <RecallSettings
                    hideLegend
                    settings={draft}
                    onChange={setDraft}
                    disabled={save.isPending}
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
