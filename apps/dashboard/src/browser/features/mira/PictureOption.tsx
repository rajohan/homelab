import type { ReactNode } from "react";

/**
 * One choice of an agent picture's colour or icon: a radio drawn as a square tile that
 * fills its column, named for assistive technology.
 * @returns The radio and its tile.
 */
export function PictureOption({
    name,
    label,
    checked,
    disabled,
    onChange,
    className,
    children,
}: {
    /** The radio group the choice belongs to. */
    readonly name: string;
    readonly label: string;
    readonly checked: boolean;
    readonly disabled: boolean;
    readonly onChange: () => void;
    /** The tile's colour and text. */
    readonly className: string;
    readonly children?: ReactNode;
}) {
    return (
        <label title={label}>
            <input
                type="radio"
                name={name}
                checked={checked}
                disabled={disabled}
                onChange={onChange}
                className="peer sr-only"
            />
            <span className="sr-only">{label}</span>
            <span
                aria-hidden="true"
                className={`grid aspect-square w-full cursor-pointer place-items-center rounded-lg ring-offset-2 ring-offset-surface-panel peer-checked:ring-2 peer-checked:ring-accent-300 peer-focus-visible:outline-2 peer-focus-visible:outline-offset-4 peer-focus-visible:outline-accent-500 peer-disabled:cursor-default ${className}`}
            >
                {children}
            </span>
        </label>
    );
}
