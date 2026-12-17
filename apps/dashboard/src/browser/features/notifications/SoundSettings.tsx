import { IconButton, Notice, SectionPanel, Switch } from "@homelab/ui";
import { Play, Volume2 } from "lucide-react";
import { useState } from "react";

import { hasDesktopBridge } from "../mira/desktopClient";
import { playSound, setSound, useSounds } from "./sounds";

const rows = [
    ["message", "New messages", "Replies in chats and linked tasks."],
    ["notification", "Notifications", "New items in your notification inbox."],
    [
        "attention",
        "Needs your attention",
        "Questions and restart approvals from Mira or specialists.",
    ],
] as const;

/** Control and preview dashboard sounds on this browser without changing other devices.
 * @returns A master switch and an independent preference for each sound.
 */
export function SoundSettings() {
    const settings = useSounds();
    const [temporary, setTemporary] = useState(false);
    const [failed, setFailed] = useState(false);
    function change(key: keyof typeof settings, enabled: boolean) {
        setTemporary(!setSound(key, enabled));
    }
    return (
        <SectionPanel title="Sounds" icon={Volume2}>
            <Switch
                label="Play sounds"
                description={
                    hasDesktopBridge()
                        ? "In the Windows app only. Browser sounds are separate."
                        : "In this browser only. Windows app sounds are separate."
                }
                checked={settings.enabled}
                onChange={(value) => change("enabled", value)}
            />
            {temporary && (
                <Notice tone="warning">
                    This browser can only remember your choices in this tab.
                </Notice>
            )}
            <div className="divide-y divide-primary-700 border-t border-primary-700">
                {rows.map(([key, label, description]) => (
                    <div
                        key={key}
                        className="flex min-w-0 items-center gap-3 py-3 last:pb-0"
                    >
                        <IconButton
                            icon={Play}
                            label={"Preview " + label.toLowerCase()}
                            onClick={() => {
                                setFailed(false);
                                void playSound(key).catch(() => setFailed(true));
                            }}
                        />
                        <Switch
                            label={label}
                            description={description}
                            checked={settings[key]}
                            onChange={(value) => change(key, value)}
                        />
                    </div>
                ))}
            </div>
            {failed && (
                <Notice tone="warning">
                    Sound could not play. Check your browser’s audio permissions.
                </Notice>
            )}
        </SectionPanel>
    );
}
