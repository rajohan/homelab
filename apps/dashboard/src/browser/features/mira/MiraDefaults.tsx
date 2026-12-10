import type { MiraModel } from "@homelab/contracts/mira";
import { Fieldset, FormField, Select } from "@homelab/ui";

import { FallbackModels } from "./FallbackModels";
import { keptChoice, ownThinking, thinkingName } from "./modelChoices";

/** Mira's defaults: the model, thinking level and fallback models work uses when it
 * chooses none. */
export interface MiraDefaultChoice {
    readonly model: string | null;
    readonly effort: string | null;
    readonly fallbackModels: readonly string[];
}

/**
 * Choose the model, thinking level and fallback models that tasks, reminders,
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
    const own = models.find((entry) => entry.isDefault);
    const selected = models.find((entry) => entry.model === (value.model ?? own?.model));
    const options = [
        keptChoice(own ? own.displayName || own.model : "None", "provider's default"),
        ...models.map((entry) => ({
            value: entry.model,
            label: entry.displayName || entry.model,
        })),
    ];
    if (value.model && !models.some((entry) => entry.model === value.model))
        options.push({ value: value.model, label: `${value.model} (unavailable)` });
    return (
        <Fieldset legend="Mira's defaults">
            <div className="grid gap-4 sm:grid-cols-2">
                <FormField label="Default model">
                    <Select
                        label="Default model"
                        value={value.model ?? ""}
                        disabled={!fresh || disabled}
                        options={options}
                        onChange={(next) => {
                            const entry = models.find((item) => item.model === next);
                            onChange({
                                ...value,
                                model: next || null,
                                effort: entry?.supportedReasoningEfforts.some(
                                    (item) => item.reasoningEffort === value.effort
                                )
                                    ? value.effort
                                    : null,
                            });
                        }}
                    />
                </FormField>
                {/* A thinking level goes with a chosen model. */}
                {value.model &&
                    selected &&
                    selected.supportedReasoningEfforts.length > 0 && (
                        <FormField label="Default thinking">
                            <Select
                                label="Default thinking level"
                                value={value.effort ?? ""}
                                disabled={!fresh || disabled}
                                options={[
                                    selected.defaultReasoningEffort
                                        ? keptChoice(ownThinking(selected), "model's own")
                                        : { value: "", label: ownThinking(selected) },
                                    ...selected.supportedReasoningEfforts.map(
                                        (entry) => ({
                                            value: entry.reasoningEffort,
                                            label: thinkingName(entry.reasoningEffort),
                                        })
                                    ),
                                ]}
                                onChange={(next) =>
                                    onChange({ ...value, effort: next || null })
                                }
                            />
                        </FormField>
                    )}
            </div>
            <FallbackModels
                owner="mira"
                value={value.fallbackModels}
                onChange={(fallbackModels) => onChange({ ...value, fallbackModels })}
                models={models}
                fresh={fresh}
                disabled={disabled}
            />
        </Fieldset>
    );
}
