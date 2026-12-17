import { Check } from "lucide-react";
import type { ReactNode } from "react";

/**
 * Render a compact controlled checkbox with shared pointer, focus and check styling.
 * @param props - Accessible label, selection state and optional disabled state.
 * @returns A keyboard-operable checkbox with an explicitly white checkmark.
 */
export function Checkbox({
    children,
    checked,
    disabled = false,
    label,
    onChange,
}: {
    readonly children?: ReactNode;
    readonly checked: boolean;
    readonly disabled?: boolean;
    readonly label: string;
    readonly onChange: (checked: boolean) => void;
}) {
    return (
        <label
            className={
                children
                    ? "relative flex min-h-11 cursor-pointer items-start gap-2.5 rounded-md px-2.5 py-3 leading-5 text-primary-100 hover:bg-white/7 has-focus-visible:bg-white/7"
                    : "relative inline-grid size-4 shrink-0 place-content-center"
            }
        >
            <span
                className={
                    children
                        ? "relative mt-0.5 inline-flex size-4 shrink-0"
                        : "relative inline-flex size-4"
                }
            >
                <input
                    type="checkbox"
                    aria-label={label}
                    checked={checked}
                    disabled={disabled}
                    onChange={(e) => onChange(e.currentTarget.checked)}
                    className="peer size-4 cursor-pointer appearance-none rounded border border-primary-500 bg-primary-800 transition-colors checked:border-accent-500 checked:bg-accent-600 hover:border-accent-400 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-300 disabled:cursor-not-allowed disabled:opacity-50 forced-colors:appearance-auto"
                />
                <Check
                    aria-hidden="true"
                    strokeWidth={3}
                    className="pointer-events-none absolute inset-px size-3.5 text-white opacity-0 peer-checked:opacity-100 forced-colors:hidden"
                />
            </span>
            {children}
        </label>
    );
}
