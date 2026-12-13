import type { MiraChatSettings } from "@homelab/contracts/mira";
import { useEffect, useState } from "react";

import { useIdentityClient } from "../../identity/IdentityClientContext";
import { readChatDisplay, saveChatDisplay } from "./chatDisplay";
import { ChatSettings } from "./ChatSettings";
import { useChatModels } from "./useChatModels";
import { MiraVoiceConnection } from "./voiceConnection";

/** Edit preferences locally until the first message creates this conversation.
 * @param props - The reserved conversation identity, its current draft and save/close callbacks.
 * @returns The normal chat settings dialog with draft persistence.
 */
export function DraftChatSettings({
    id,
    settings,
    channelThread,
    onSave,
    onClose,
}: {
    readonly id: string;
    readonly channelThread: boolean;
    readonly settings: MiraChatSettings;
    readonly onSave: (settings: MiraChatSettings) => void;
    readonly onClose: () => void;
}) {
    const catalog = useChatModels();
    const [display, setDisplay] = useState(readChatDisplay);
    const identity = useIdentityClient();
    const [voice] = useState(() => new MiraVoiceConnection(id, identity, () => {}, true));
    useEffect(() => {
        voice.mount();
        return () => voice.destroy();
    }, [voice]);
    return (
        <ChatSettings
            destination={{ saveDraft: onSave }}
            settings={settings}
            channelThread={channelThread}
            models={catalog.data?.models ?? []}
            fresh={!catalog.isError && !!catalog.data?.fresh}
            display={display}
            onDisplayChange={(next) => {
                setDisplay(next);
                saveChatDisplay(next);
            }}
            voice={voice}
            onClose={onClose}
        />
    );
}
