import type { MiraModel } from "@homelab/contracts/mira";
import { FormField, Select } from "@homelab/ui";
import { useRef } from "react";

import { FallbackModel } from "./FallbackModel";
import {
    compatibleEffort,
    keptChoice,
    modelOptions,
    thinkingOptions,
} from "./modelChoices";

/** Mira's defaults: the model, thinking level and fallback model work uses when it
 * chooses none. */
export interface MiraDefaultChoice {
    readonly model: string | null;
    readonly effort: string | null;
    readonly fallbackModels: readonly string[];
}

/**
 * Choose the model, thinking level and fallback model that tasks, reminders,
 * automations and conversations use when they choose none.
 * @returns Controlled fields for Mira's defaults.
 */
export function MiraDefaults({
    value,
    onChange,
    models,
    fresh,
    disabled = false,
}: {
    readonly value: MiraDefaultChoice;
    readonly onChange: (value: MiraDefaultChoice) => void;
    readonly models: readonly MiraModel[];
    readonly fresh: boolean;
    readonly disabled?: boolean;
}) {
    const modelButton = useRef<HTMLButtonElement>(null);
    const own = models.find((entry) => entry.isDefault);
    const selected = models.find((entry) => entry.model === (value.model ?? own?.model));
    const options = modelOptions(
        models,
        value.model,
        keptChoice(own ? own.displayName || own.model : "None", "provider's default")
    );
    // A thinking level goes with a chosen model.
    const thinking =
        value.model &&
        selected &&
        (selected.supportedReasoningEfforts.length > 0 || !!value.effort);
    return (
        <div className="grid grid-cols-1 gap-4">
            <div
                className={
                    thinking
                        ? "grid grid-cols-1 gap-4 sm:grid-cols-2"
                        : "grid grid-cols-1 gap-4"
                }
            >
                <FormField label="Default model">
                    <Select
                        triggerRef={modelButton}
                        label="Default model"
                        value={value.model ?? ""}
                        disabled={!fresh || disabled}
                        options={options}
                        onChange={(next) => {
                            const entry = models.find((item) => item.model === next);
                            onChange({
                                ...value,
                                model: next || null,
                                effort: compatibleEffort(entry, value.effort),
                            });
                        }}
                    />
                </FormField>
                {thinking && (
                    <FormField label="Default thinking">
                        <Select
                            returnFocusRef={modelButton}
                            label="Default thinking level"
                            value={value.effort ?? ""}
                            disabled={!fresh || disabled}
                            options={thinkingOptions(selected, value.effort)}
                            onChange={(next) =>
                                onChange({ ...value, effort: next || null })
                            }
                        />
                    </FormField>
                )}
            </div>
            <FallbackModel
                owner="mira"
                value={value.fallbackModels}
                onChange={(fallbackModels) => onChange({ ...value, fallbackModels })}
                models={models}
                fresh={fresh}
                disabled={disabled}
            />
        </div>
    );
}
