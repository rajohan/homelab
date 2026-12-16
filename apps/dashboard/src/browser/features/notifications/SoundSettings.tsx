import { IconButton, Notice, SectionPanel, Switch } from "@homelab/ui";
import { AudioLines, Play, Volume2, VolumeX } from "lucide-react";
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
    const Speaker = settings.enabled ? Volume2 : VolumeX;
    const [temporary, setTemporary] = useState(false);
    const [failed, setFailed] = useState(false);
    function change(key: keyof typeof settings, enabled: boolean) {
        setTemporary(!setSound(key, enabled));
    }
    return (
        <SectionPanel title="Sounds" icon={AudioLines}>
            <div className="divide-y divide-primary-700">
                <div className="flex min-w-0 items-start gap-3 pb-3">
                    <span
                        aria-hidden="true"
                        className="grid h-7 w-5 shrink-0 place-items-center text-primary-300"
                    >
                        <Speaker size={20} />
                    </span>
                    <Switch
                        className="[&_label]:leading-7"
                        label="Play sounds"
                        description={
                            hasDesktopBridge()
                                ? "In the Windows app only. Browser sounds are separate."
                                : "In this browser only. Windows app sounds are separate."
                        }
                        checked={settings.enabled}
                        onChange={(value) => change("enabled", value)}
                    />
                </div>
                {rows.map(([key, label, description]) => (
                    <div
                        key={key}
                        className="flex min-w-0 items-start gap-3 py-3 last:pb-0"
                    >
                        <IconButton
                            // Align the 20px glyph with the heading while keeping a 44px touch target.
                            className="relative -mx-1.5 -mt-0.5 size-8 after:absolute after:-inset-1.5"
                            icon={Play}
                            label={"Preview " + label.toLowerCase()}
                            onClick={() => {
                                setFailed(false);
                                void playSound(key).catch(() => setFailed(true));
                            }}
                        />
                        <Switch
                            className="[&_label]:leading-7"
                            label={label}
                            description={description}
                            checked={settings[key]}
                            disabled={!settings.enabled}
                            onChange={(value) => change(key, value)}
                        />
                    </div>
                ))}
            </div>
            {temporary && (
                <Notice tone="warning">
                    This browser can only remember your choices in this tab.
                </Notice>
            )}
            {failed && (
                <Notice tone="warning">
                    Sound could not play. Check your browser’s audio permissions.
                </Notice>
            )}
        </SectionPanel>
    );
}
