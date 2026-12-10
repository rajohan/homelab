import { useLayoutEffect, useRef } from "react";

/**
 * Edit a name where it is shown. Enter or leaving the field keeps the text, Escape
 * keeps the old name.
 * @returns A focused, selected text field.
 */
export function InlineName({
    label,
    initial,
    maxLength,
    onDone,
}: {
    readonly label: string;
    readonly initial: string;
    readonly maxLength: number;
    /**
     * Called once with the new name, or undefined when it is unchanged or the edit was
     * cancelled, and whether the keyboard ended the edit so focus can return.
     */
    readonly onDone: (name: string | undefined, keyboard: boolean) => void;
}) {
    const field = useRef<HTMLInputElement>(null);
    const finished = useRef(false);
    useLayoutEffect(() => {
        field.current?.focus();
        field.current?.select();
    }, []);
    const finish = (keep: boolean, keyboard: boolean) => {
        if (finished.current) return;
        finished.current = true;
        const name = field.current?.value.trim() ?? "";
        onDone(keep && name && name !== initial ? name : undefined, keyboard);
    };
    return (
        <input
            ref={field}
            type="text"
            aria-label={label}
            defaultValue={initial}
            maxLength={maxLength}
            onKeyDown={(event) => {
                if (event.key === "Enter") {
                    event.preventDefault();
                    finish(true, true);
                } else if (event.key === "Escape") {
                    event.preventDefault();
                    event.stopPropagation();
                    finish(false, true);
                }
            }}
            onBlur={() => finish(true, false)}
            className="min-h-9 w-full min-w-0 rounded-lg border border-accent-400 bg-primary-950 px-2.5 py-1 text-sm text-primary-50 outline-none focus:ring-2 focus:ring-accent-400"
        />
    );
}
