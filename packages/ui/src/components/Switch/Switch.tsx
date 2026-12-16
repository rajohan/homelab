import { Minus } from "lucide-react";
import { type ReactNode, useContext, useId } from "react";

import { cn } from "../../lib/classNames";
import { FormFieldInvalidContext } from "../../lib/formFieldContext";

/**
 * Render a labelled switch, with a mixed state for controls that govern several settings.
 * @returns A controlled switch or tri-state checkbox with a shared track and label.
 */
export function Switch({
    checked,
    className,
    description,
    disabled,
    error,
    hideLabel = false,
    indeterminate,
    invalid,
    label,
    name,
    onChange,
}: {
    readonly checked: boolean;
    readonly className?: string;
    readonly description?: ReactNode;
    readonly disabled?: boolean;
    readonly error?: ReactNode;
    readonly hideLabel?: boolean;
    readonly indeterminate?: boolean;
    readonly invalid?: boolean;
    readonly label: ReactNode;
    readonly name?: string;
    readonly onChange: (checked: boolean) => void;
}) {
    const id = useId();
    const inheritedInvalid = useContext(FormFieldInvalidContext);
    const resolvedInvalid = (invalid ?? inheritedInvalid) || error !== undefined;
    const thumb = (
        <span
            aria-hidden="true"
            className={cn(
                "flex size-4 translate-x-1 items-center justify-center rounded-full bg-white shadow transition-transform motion-reduce:transition-none",
                checked && !indeterminate && "translate-x-6",
                indeterminate && "translate-x-3.5"
            )}
        >
            {indeterminate && (
                <Minus size={12} strokeWidth={3} className="text-accent-900" />
            )}
        </span>
    );
    return (
        <div
            className={cn(
                "flex w-full max-w-full min-w-0 items-start justify-between gap-3",
                className
            )}
        >
            <div className={cn("min-w-0 flex-1", hideLabel && "sr-only")}>
                <label
                    htmlFor={id}
                    data-disabled={disabled || undefined}
                    className="block cursor-pointer text-sm font-medium wrap-break-word text-primary-200 data-disabled:cursor-not-allowed data-disabled:opacity-60"
                >
                    {label}
                </label>
                {description !== undefined && (
                    <div
                        id={id + "-hint"}
                        data-disabled={disabled || undefined}
                        className="mt-0.5 text-xs leading-5 wrap-break-word text-primary-400 data-disabled:opacity-60"
                    >
                        {description}
                    </div>
                )}
                {error !== undefined && (
                    <div id={id + "-error"} className="mt-1 text-sm text-red-300">
                        {error}
                    </div>
                )}
            </div>
            <span className="relative my-0.5 flex h-6 w-11 shrink-0 items-center">
                <input
                    id={id}
                    name={name}
                    type="checkbox"
                    role={indeterminate === undefined ? "switch" : undefined}
                    checked={checked}
                    disabled={disabled}
                    onChange={(e) => onChange(e.currentTarget.checked)}
                    ref={(input) => {
                        if (input) input.indeterminate = !!indeterminate;
                    }}
                    aria-invalid={resolvedInvalid}
                    aria-describedby={
                        [
                            description !== undefined && id + "-hint",
                            error !== undefined && id + "-error",
                        ]
                            .filter(Boolean)
                            .join(" ") || undefined
                    }
                    className={cn(
                        "peer absolute inset-x-0 h-11 w-full cursor-pointer opacity-0 disabled:cursor-not-allowed",
                        "forced-colors:opacity-100"
                    )}
                />
                <span
                    aria-hidden="true"
                    className={cn(
                        "pointer-events-none flex h-6 w-11 items-center rounded-full bg-primary-600 shadow-inner transition-colors peer-checked:bg-accent-600 peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-accent-300 peer-enabled:peer-hover:bg-primary-500 peer-checked:peer-enabled:peer-hover:bg-accent-500 peer-disabled:opacity-50 forced-colors:hidden",
                        indeterminate && "bg-accent-800",
                        resolvedInvalid && "ring-1 ring-red-400"
                    )}
                >
                    {thumb}
                </span>
            </span>
        </div>
    );
}
