import { Ellipsis } from "lucide-react";
import { useId, useState } from "react";

import { EmojiPickerPanel } from "./EmojiPickerPanel";

/** The reactions offered first, each with the name a screen reader gives it. */
const QUICK = [
    ["👍", "Thumbs up"],
    ["❤️", "Red heart"],
    ["😂", "Face with tears of joy"],
    ["🎉", "Party popper"],
    ["👀", "Eyes"],
    ["✅", "Check mark"],
    ["🙏", "Folded hands"],
] as const;

/** Emoji the operator may give one message. */
const EACH = 3;

const choice =
    "grid h-11 w-full cursor-pointer place-items-center rounded-lg transition-colors outline-none hover:bg-primary-700 focus-visible:ring-2 focus-visible:ring-accent-300 disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:bg-transparent pointer-fine:h-9";

/**
 * Quick reactions to a message, and the full emoji picker for any other.
 * @returns The reaction popover's choices: the operator's own pressed, the rest offered
 * while the message has room for another of theirs.
 */
export function ReactionChoices({
    given,
    onReact,
}: {
    /** The emoji the operator already gave the message. */
    readonly given: readonly string[];
    /** Give an emoji, or take back one already given. */
    readonly onReact: (emoji: string) => void;
}) {
    const [more, setMore] = useState(false);
    const picker = useId();
    const full = given.length >= EACH;
    return (
        <div className="grid gap-3">
            <fieldset
                aria-label="Quick reactions"
                className="grid min-w-0 grid-cols-8 gap-1"
            >
                {QUICK.map(([emoji, name]) => {
                    const mine = given.includes(emoji);
                    return (
                        <button
                            key={emoji}
                            type="button"
                            aria-label={name}
                            title={name}
                            aria-pressed={mine}
                            disabled={full && !mine}
                            onClick={() => onReact(emoji)}
                            className={`${choice} text-xl ${mine ? "bg-accent-900 ring-1 ring-accent-400" : ""}`}
                        >
                            <span aria-hidden="true">{emoji}</span>
                        </button>
                    );
                })}
                <button
                    type="button"
                    aria-label="More emoji"
                    title="More emoji"
                    aria-expanded={more}
                    aria-controls={picker}
                    disabled={full}
                    onClick={() => setMore(!more)}
                    className={`${choice} text-primary-300`}
                >
                    <Ellipsis size={20} aria-hidden="true" />
                </button>
            </fieldset>
            {full && (
                <p className="text-xs text-primary-300">
                    You gave this message three reactions. Take one back to give another.
                </p>
            )}
            <div id={picker} hidden={!more || full} className="-mx-3 -mb-3">
                {more && !full && <EmojiPickerPanel onPick={onReact} />}
            </div>
        </div>
    );
}
