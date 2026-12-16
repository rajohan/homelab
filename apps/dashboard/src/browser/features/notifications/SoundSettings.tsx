import { Card, Notice, Switch } from "@homelab/ui";
import { Bell, Hand, MessageSquare, Play, Volume2, VolumeX } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { hasDesktopBridge } from "../mira/desktopClient";
import { createSound, setSound, useSounds } from "./sounds";

// The previews use the peak envelope of each bundled effect in 40 equal windows.
// Trailing quiet windows are drawn at the minimum height.
const rows = [
    {
        id: "message",
        icon: MessageSquare,
        title: "New messages",
        detail: "Replies in chats and linked tasks.",
        peaks: [13, 13, 11, 10, 9, 8, 6, 6, 5, 4, 4, 3, 3, 2, 2, 2, 2],
    },
    {
        id: "notification",
        icon: Bell,
        title: "Notifications",
        detail: "New items in your notification inbox.",
        peaks: [
            13, 13, 11, 10, 9, 8, 7, 7, 7, 7, 6, 6, 6, 5, 5, 4, 3, 3, 3, 3, 3, 3, 3, 3, 3,
            2, 2,
        ],
    },
    {
        id: "attention",
        icon: Hand,
        title: "Needs your attention",
        detail: "Questions and restart approvals from Mira or specialists.",
        peaks: [
            11, 10, 8, 7, 6, 5, 4, 3, 3, 3, 2, 2, 1, 13, 12, 11, 9, 8, 6, 5, 4, 4, 3, 3,
            2, 2, 2,
        ],
    },
] as const;
type Sound = (typeof rows)[number]["id"];

/** Manage this client's alert preferences and preview one effect at a time, even while muted.
 * @returns Device-specific master control, three remembered choices and manual preview feedback.
 */
export function SoundSettings() {
    const settings = useSounds();
    const Speaker = settings.enabled ? Volume2 : VolumeX;
    const [temporary, setTemporary] = useState(false);
    const [failed, setFailed] = useState(false);
    const playing = useRef<HTMLAudioElement | null>(null);
    const [sample, setSample] = useState<Sound>();
    useEffect(
        () => () => {
            if (playing.current) {
                playing.current.pause();
                playing.current = null;
                setSample(undefined);
            }
        },
        []
    );
    function change(key: keyof typeof settings, enabled: boolean) {
        setTemporary(!setSound(key, enabled));
    }
    function preview(id: Sound) {
        playing.current?.pause();
        const audio = createSound(id);
        playing.current = audio;
        setFailed(false);
        setSample(id);
        const finish = (error: boolean) => {
            if (playing.current !== audio) return;
            playing.current = null;
            setSample(undefined);
            setFailed(error);
        };
        audio.addEventListener("ended", () => finish(false), { once: true });
        audio.addEventListener("error", () => finish(true), { once: true });
        void audio.play().catch(() => finish(true));
    }
    return (
        <Card aria-label="Sounds" className="@container/sounds space-y-4">
            <div className="flex min-w-0 items-start gap-3 border-b border-primary-700 pb-4">
                <Speaker
                    size={20}
                    aria-hidden="true"
                    className="h-7 w-5 shrink-0 text-accent-300"
                />
                <Switch
                    className="[&_label]:text-base [&_label]:leading-7 [&_label]:font-semibold [&_label]:text-primary-50"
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
            {temporary && (
                <Notice tone="warning">
                    Your choices apply only to this tab. Local storage is unavailable.
                </Notice>
            )}
            {failed && (
                <Notice tone="warning">
                    Sound could not play. Check your audio permissions.
                </Notice>
            )}
            <ul className="grid min-w-0 grid-cols-1 gap-3 @min-[57rem]/sounds:grid-cols-3">
                {rows.map(({ id, icon: Icon, title, detail, peaks }) => {
                    const selected = settings.enabled && settings[id];
                    const active = sample === id;
                    const idleTint = selected ? "text-accent-400" : "text-primary-400";
                    return (
                        <li
                            key={id}
                            className="flex min-w-0 flex-col justify-between gap-3 rounded-xl border border-white/8 bg-surface-card p-3 @min-[25rem]/sounds:p-4"
                        >
                            <div className="flex min-w-0 items-start gap-2.5">
                                <Icon
                                    aria-hidden="true"
                                    size={18}
                                    className={`h-7 w-5 shrink-0 ${selected ? "text-accent-300" : "text-primary-400"}`}
                                />
                                <Switch
                                    className="[&_label]:leading-7"
                                    label={title}
                                    description={detail}
                                    checked={settings[id]}
                                    disabled={!settings.enabled}
                                    onChange={(value) => change(id, value)}
                                />
                            </div>
                            <button
                                type="button"
                                aria-label={"Preview " + title.toLowerCase()}
                                onClick={() => preview(id)}
                                className="group/preview flex min-h-11 w-full min-w-0 cursor-pointer items-center gap-3 rounded-lg border border-white/8 bg-black/20 px-3 py-1.5 text-sm font-medium text-primary-200 transition-colors hover:border-primary-500 hover:bg-white/5 hover:text-primary-50 focus-visible:outline-2 focus-visible:outline-accent-300 motion-reduce:transition-none"
                            >
                                <Play size={15} aria-hidden="true" className="shrink-0" />
                                Preview
                                <svg
                                    aria-hidden="true"
                                    viewBox="0 0 160 28"
                                    preserveAspectRatio="none"
                                    className={`h-7 min-w-0 flex-1 transition-colors group-hover/preview:text-accent-300 motion-reduce:transition-none ${active ? "text-accent-200" : idleTint}`}
                                >
                                    {Array.from({ length: 40 }, (_, i) => {
                                        const peak = peaks[i] ?? 1;
                                        return (
                                            <rect
                                                key={i}
                                                x={4 * i + 1}
                                                y={14 - peak}
                                                width={2}
                                                height={peak * 2}
                                                rx={1}
                                                fill="currentColor"
                                                className={`origin-center motion-safe:transition-transform motion-safe:duration-150 ${active ? "" : "scale-y-75"}`}
                                            />
                                        );
                                    })}
                                </svg>
                            </button>
                        </li>
                    );
                })}
            </ul>
        </Card>
    );
}
