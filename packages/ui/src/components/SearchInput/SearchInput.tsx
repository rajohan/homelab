import { Search, X } from "lucide-react";
import { type KeyboardEventHandler, type ReactNode, useRef } from "react";

import { cn } from "../../lib/classNames";
import { IconButton } from "../Button/IconButton";
import { Input } from "../Input/Input";

interface SearchInputProps {
    readonly className?: string;
    readonly endAction?: ReactNode;
    readonly clearLabel?: string;
    readonly disabled?: boolean;
    readonly label: string;
    readonly initialFocus?: boolean;
    readonly maxLength?: number;
    readonly onChange: (value: string) => void;
    readonly placeholder?: string;
    readonly onKeyDown?: KeyboardEventHandler<HTMLInputElement>;
    readonly value: string;
}

/**
 * Render a controlled search field with an explicit keyboard-accessible clear action.
 * @returns A shared search control that restores input focus after clearing.
 */
export function SearchInput({
    className,
    endAction,
    initialFocus,
    clearLabel = "Clear search",
    disabled,
    label,
    maxLength,
    onChange,
    placeholder,
    onKeyDown,
    value,
}: SearchInputProps) {
    const input = useRef<HTMLInputElement>(null);
    return (
        <div
            className={cn(
                "relative min-w-0",
                endAction && "@container/search",
                className
            )}
        >
            <Search
                aria-hidden="true"
                size={18}
                className={cn(
                    "pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-primary-400",
                    endAction && "@max-[13rem]/search:hidden"
                )}
            />
            <Input
                ref={input}
                data-autofocus={initialFocus || undefined}
                onKeyDown={onKeyDown}
                aria-label={label}
                className={cn(
                    "pl-10 [&::-webkit-search-cancel-button]:appearance-none",
                    value ? "pr-12" : "pr-3",
                    endAction && "@max-[13rem]/search:pl-3",
                    endAction && (value ? "pr-24" : "pr-12")
                )}
                disabled={disabled}
                maxLength={maxLength}
                onChange={(event) => {
                    const next = event.currentTarget.value;
                    // Pasted input can exceed the native limit. Keep UTF-16 pairs intact.
                    if (maxLength !== undefined && next.length > maxLength)
                        onChange(
                            next.slice(0, maxLength).replace(/[\uD800-\uDBFF]$/u, "")
                        );
                    else onChange(next);
                }}
                placeholder={placeholder}
                type="search"
                value={value}
            />
            {value.length > 0 && (
                <IconButton
                    className={cn(
                        "absolute top-1/2 -translate-y-1/2 rounded-xl border-[6px] border-transparent bg-clip-padding text-primary-400 focus-visible:ring-inset",
                        endAction ? "right-11" : "right-0"
                    )}
                    disabled={disabled}
                    icon={X}
                    label={clearLabel}
                    onClick={() => {
                        onChange("");
                        input.current?.focus();
                    }}
                />
            )}
            {endAction && (
                <div className="absolute top-1/2 right-0 flex -translate-y-1/2">
                    {endAction}
                </div>
            )}
        </div>
    );
}
