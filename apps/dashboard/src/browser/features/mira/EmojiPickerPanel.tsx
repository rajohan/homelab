import { SearchInput } from "@homelab/ui";
import { useEffect, useRef, useState } from "react";

import { catalog, groups, matchesEmoji, toned, tones } from "./emojiCatalog";

const historyKey = "homelab.emoji.recent";
const toneNames = ["Default", "Light", "Medium light", "Medium", "Medium dark", "Dark"];
function recentEmoji(): string[] {
    try {
        const items: unknown = JSON.parse(localStorage.getItem(historyKey) ?? "[]");
        if (Array.isArray(items))
            return items
                .filter((x): x is string => typeof x === "string" && x.length < 32)
                .slice(0, 24);
    } catch {
        /* Storage can be disabled in private sessions. */
    }
    return [];
}

/** Browse native emoji in the composer and reactions, with optional paired tones.
 * @returns Search, category navigation and a keyboard navigable set of results.
 */
export function EmojiPickerPanel({
    onPick,
}: {
    readonly onPick: (emoji: string) => void;
}) {
    const [recent] = useState(recentEmoji);
    const [search, setSearch] = useState("");
    const [group, setGroup] = useState(groups[0] ?? "");
    const [tone, setTone] = useState("");
    const [other, setOther] = useState("");
    const panel = useRef<HTMLDivElement>(null);
    const term = search.trim().toLowerCase().replaceAll(/^:|:$/g, "");
    const list = catalog.filter((item) =>
        term ? matchesEmoji(item, term) : item.category === group
    );
    const choices = list.map((item) => ({
        label: item.description,
        emoji: toned(item.emoji, tone, other || tone),
    }));
    if (!term && group === groups[0]) {
        const seen = new Set(recent);
        choices.unshift(...recent.map((emoji) => ({ label: "Recent " + emoji, emoji })));
        for (let i = choices.length - 1; i >= recent.length; i--)
            if (seen.has(choices[i]!.emoji)) choices.splice(i, 1);
    }
    useEffect(() => {
        if (matchMedia("(pointer: fine)").matches)
            panel.current?.querySelector("input")?.focus({ preventScroll: true });
    }, []);
    function choose(emoji: string) {
        try {
            localStorage.setItem(
                historyKey,
                JSON.stringify(
                    [emoji, ...recent.filter((item) => item !== emoji)].slice(0, 24)
                )
            );
        } catch {
            /* Selection works without storage. */
        }
        onPick(emoji);
    }
    return (
        <div
            ref={panel}
            className="flex h-[min(24rem,48dvh)] min-h-0 flex-col gap-2 overflow-y-auto p-2"
        >
            <SearchInput
                label="Search emojis"
                value={search}
                onChange={setSearch}
                placeholder="Search emojis"
                onKeyDown={(event) => {
                    if (
                        event.nativeEvent.isComposing ||
                        event.altKey ||
                        event.ctrlKey ||
                        event.metaKey
                    )
                        return;
                    if (event.key === "ArrowDown") {
                        event.preventDefault();
                        panel.current
                            ?.querySelector<HTMLButtonElement>("fieldset button")
                            ?.focus();
                    } else if (event.key === "Enter") {
                        event.preventDefault();
                        if (term && !event.repeat && choices[0]) choose(choices[0].emoji);
                    }
                }}
            />
            <div className="flex items-center gap-1 text-xs">
                <select
                    aria-label="Emoji category"
                    value={term ? "" : group}
                    onChange={(e) => {
                        setGroup(e.target.value);
                        setSearch("");
                    }}
                    className="h-form-control min-w-0 flex-1 rounded-lg bg-primary-800 px-2"
                >
                    {term && (
                        <option value="" disabled>
                            Search results
                        </option>
                    )}
                    {groups.map((name) => (
                        <option key={name}>{name}</option>
                    ))}
                </select>
                {[false, true].map((second) =>
                    second && !tone ? null : (
                        <select
                            key={String(second)}
                            aria-label={second ? "Second skin tone" : "Skin tone"}
                            className="h-form-control w-14 rounded-lg bg-primary-800 px-1 text-base"
                            value={second ? other : tone}
                            onChange={(e) => {
                                if (second) setOther(e.target.value);
                                else {
                                    setTone(e.target.value);
                                    setOther("");
                                }
                            }}
                        >
                            {tones.map((item, i) => (
                                <option key={item} value={item}>
                                    {"👋" + (item || (second ? tone : ""))}{" "}
                                    {second && !item ? "Same" : toneNames[i]}
                                </option>
                            ))}
                        </select>
                    )
                )}
            </div>
            <fieldset
                key={group + ":" + term}
                className="grid min-h-16 flex-1 auto-rows-max grid-cols-[repeat(auto-fit,minmax(2.25rem,1fr))] content-start overflow-y-auto overscroll-contain pointer-coarse:grid-cols-[repeat(auto-fit,minmax(2.75rem,1fr))]"
                aria-label="Emojis"
            >
                {choices.map(({ emoji, label }, i) => (
                    <button
                        type="button"
                        key={emoji}
                        onKeyDown={(e) => {
                            const buttons = [
                                ...(e.currentTarget.parentElement?.querySelectorAll(
                                    "button"
                                ) ?? []),
                            ];
                            const columns = buttons.filter(
                                (b) => b.offsetTop === buttons[0]?.offsetTop
                            ).length;
                            const index = buttons.indexOf(e.currentTarget);
                            const next: Record<string, number> = {
                                ArrowDown: index + columns,
                                ArrowUp: index - columns,
                                ArrowRight: index + 1,
                                ArrowLeft: index - 1,
                                Home: 0,
                                End: buttons.length - 1,
                            };
                            const target = next[e.key];
                            if (target !== undefined) {
                                e.preventDefault();
                                if (target < 0 && e.key === "ArrowUp")
                                    panel.current?.querySelector("input")?.focus();
                                else buttons[target]?.focus();
                            }
                        }}
                        tabIndex={i === 0 ? 0 : -1}
                        aria-label={label}
                        title={label}
                        onClick={() => choose(emoji)}
                        className="h-9 cursor-pointer rounded-lg text-xl transition-colors hover:bg-primary-700 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 pointer-coarse:h-11"
                    >
                        {emoji}
                    </button>
                ))}
                {choices.length === 0 && (
                    <output className="col-span-full p-4 text-center text-sm text-primary-400">
                        No matching emojis
                    </output>
                )}
            </fieldset>
        </div>
    );
}
