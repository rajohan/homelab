import {
    type BrowserViewport,
    browserViewportLimit,
    validBrowserViewport,
} from "@homelab/contracts/miraBrowserViewport";
import { Button, IconButton, Input, Select } from "@homelab/ui";
import { Check, RotateCw, X } from "lucide-react";
import { useState } from "react";

const devices = {
    phone: { mode: "mobile", width: 390, height: 844 },
    tablet: { mode: "mobile", width: 768, height: 1024 },
    laptop: { mode: "desktop", width: 1440, height: 900 },
} as const;
const options = [
    { value: "auto", label: "Browser default" },
    { value: "fit", label: "Match panel" },
    { value: "phone", label: "Phone" },
    { value: "tablet", label: "Tablet" },
    { value: "laptop", label: "Laptop" },
    { value: "desktop", label: "Custom desktop" },
    { value: "mobile", label: "Custom mobile" },
] as const;
type Choice = (typeof options)[number]["value"];

/** Adjust the actual page viewport in CSS pixels for responsive layout checks.
 * @returns A device selector, editable dimensions and orientation control.
 */
export function BrowserViewportToolbar({
    current,
    disabled,
    nativePicker = false,
    apply,
    match,
    close,
}: {
    readonly current: BrowserViewport;
    readonly disabled: boolean;
    readonly nativePicker?: boolean;
    readonly apply: (value: BrowserViewport) => void;
    readonly match: () => void;
    readonly close: () => void;
}) {
    const [draft, setDraft] = useState<{
        mode: "desktop" | "mobile";
        width: string;
        height: string;
    } | null>(null);
    const mode = draft?.mode ?? (current.mode === "mobile" ? "mobile" : "desktop");
    const width = draft?.width ?? (current.mode === "auto" ? "" : String(current.width));
    const height =
        draft?.height ?? (current.mode === "auto" ? "" : String(current.height));
    const device = (Object.keys(devices) as (keyof typeof devices)[]).find((key) => {
        const preset = devices[key];
        return (
            current.mode === preset.mode &&
            current.width === preset.width &&
            current.height === preset.height
        );
    });
    const appliedChoice = current.mode === "panel" ? "fit" : (device ?? current.mode);
    const value = draft ? mode : appliedChoice;
    const size = { mode, width: Number(width), height: Number(height) };
    const rotated = { mode, width: size.height, height: size.width };
    function choose(choice: Choice) {
        if (choice === "desktop" || choice === "mobile") {
            const fallback = choice === "desktop" ? devices.laptop : devices.phone;
            setDraft({
                mode: choice,
                width: width || String(fallback.width),
                height: height || String(fallback.height),
            });
        } else {
            setDraft(null);
            if (choice === "fit") match();
            else apply(choice === "auto" ? { mode: "auto" } : devices[choice]);
        }
    }
    return (
        <form
            aria-label="Responsive view"
            className="flex flex-wrap items-center gap-1.5 border-b border-primary-700 bg-surface-panel px-2 py-1.5"
            onSubmit={(event) => {
                event.preventDefault();
                if (!disabled && validBrowserViewport(size)) {
                    setDraft(null);
                    apply(size);
                }
            }}
        >
            {nativePicker ? (
                <select
                    aria-label="Device size"
                    className="h-form-control max-w-full cursor-pointer rounded-md border border-primary-500 bg-primary-800 px-2 text-xs text-primary-100 scheme-dark"
                    value={value}
                    disabled={disabled}
                    onChange={(event) => {
                        const option = options.find(
                            ({ value }) => value === event.target.value
                        );
                        if (option) choose(option.value);
                    }}
                >
                    {options.map(({ value, label }) => (
                        <option key={value} value={value}>
                            {label}
                        </option>
                    ))}
                </select>
            ) : (
                <Select<Choice>
                    compact
                    closeOnWindowBlur
                    label="Device size"
                    value={value}
                    options={options}
                    onChange={choose}
                    disabled={disabled}
                />
            )}
            <div className="flex items-center gap-1">
                <Input
                    type="number"
                    aria-label="Viewport width in CSS pixels"
                    placeholder="Width"
                    className="w-20 px-1.5 py-1 text-sm"
                    min={browserViewportLimit.minWidth}
                    max={browserViewportLimit.maxWidth}
                    value={width}
                    disabled={disabled}
                    onChange={(e) => setDraft({ mode, width: e.target.value, height })}
                />
                <span aria-hidden="true" className="text-primary-400">
                    ×
                </span>
                <Input
                    type="number"
                    aria-label="Viewport height in CSS pixels"
                    placeholder="Height"
                    className="w-20 px-1.5 py-1 text-sm"
                    min={browserViewportLimit.minHeight}
                    max={browserViewportLimit.maxHeight}
                    value={height}
                    disabled={disabled}
                    onChange={(e) => setDraft({ mode, width, height: e.target.value })}
                />
            </div>
            {draft && (
                <Button
                    icon={Check}
                    size="field"
                    className="px-3"
                    type="submit"
                    disabled={disabled || !validBrowserViewport(size)}
                >
                    Apply
                </Button>
            )}
            <IconButton
                label="Rotate viewport"
                icon={RotateCw}
                size="sm"
                disabled={disabled || !validBrowserViewport(rotated)}
                onClick={() => {
                    setDraft(null);
                    apply(rotated);
                }}
            />
            <IconButton
                label="Close responsive toolbar"
                icon={X}
                size="sm"
                className="ml-auto"
                onClick={close}
            />
        </form>
    );
}
