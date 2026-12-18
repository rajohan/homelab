import {
    Badge,
    FormField,
    isCancellation,
    Notice,
    QueryStatus,
    Select,
} from "@homelab/ui";
import { useLayoutEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { RecordEditor } from "../operations/RecordEditor";
import { useOperation } from "../operations/useOperation";
import { FallbackModel } from "./FallbackModel";
import {
    compatibleEffort,
    keptChoice,
    modelOptions,
    thinkingOptions,
} from "./modelChoices";
import type { WorkChoices } from "./useWorkChoices";

interface MiraDefaultChoice {
    readonly model: string | null;
    readonly effort: string | null;
    readonly fallbackModels: readonly string[];
}

function sameChoice(a: MiraDefaultChoice, b: MiraDefaultChoice) {
    return (
        a.model === b.model &&
        a.effort === b.effort &&
        a.fallbackModels.length === b.fallbackModels.length &&
        a.fallbackModels.every((model, index) => model === b.fallbackModels[index])
    );
}

/** Edit Mira's shared model, thinking level and fallback without changing the visible team card.
 * @param props - Saved choices, live catalog and focus target in the team directory.
 * @returns An editor that keeps the draft across refreshes and flags observed conflicting changes.
 */
export function MiraDefaults({
    saved,
    choices,
    triggerId,
    onClose,
}: {
    readonly saved: MiraDefaultChoice;
    readonly choices: WorkChoices;
    readonly triggerId: string;
    readonly onClose: () => void;
}) {
    const { fresh, models, catalog } = choices;
    const [original] = useState(saved);
    const [value, onChange] = useState(saved);
    const dirty = !sameChoice(original, value);
    const changed = catalog.isSuccess && !sameChoice(saved, original);
    // Another session can update the catalog while step-up is open.
    const proof = useRef<AbortController | null>(null);
    useLayoutEffect(() => {
        if (!fresh || changed) return;
        const lifetime = new AbortController();
        proof.current = lifetime;
        return () => lifetime.abort();
    }, [fresh, changed]);
    const save = useOperation(
        async (_: void, signal) => {
            await api.mira.defaultModel.mutate(
                { ...value, fallbackModels: [...value.fallbackModels] },
                { signal }
            );
            await catalog.refetch();
        },
        undefined,
        () => proof.current?.signal
    );
    const disabled = save.isPending || changed || !fresh;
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
        <RecordEditor
            kind="model selection"
            submitLabel="Save defaults"
            editing
            title="Model defaults"
            description="Mira"
            accessory={
                catalog.isSuccess && !fresh ? (
                    <Badge tone="warning">Offline</Badge>
                ) : undefined
            }
            triggerId={triggerId}
            onClose={onClose}
            dirty={dirty}
            pending={save.isPending}
            invalid={disabled || !dirty}
            error={changed && isCancellation(save.error) ? null : save.error}
            onSave={() => save.mutateAsync(undefined)}
        >
            <QueryStatus query={catalog} label="Loading models…" source="Models" />
            {changed && !save.isPending && (
                <Notice tone="warning">
                    Model defaults changed. Reopen to review the saved choices.
                </Notice>
            )}
            <FormField label="Default model">
                <Select
                    triggerRef={modelButton}
                    label="Default model"
                    value={value.model ?? ""}
                    disabled={disabled}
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
                        disabled={disabled}
                        options={thinkingOptions(selected, value.effort)}
                        onChange={(next) => onChange({ ...value, effort: next || null })}
                    />
                </FormField>
            )}
            <FallbackModel
                owner="mira"
                value={value.fallbackModels}
                onChange={(fallbackModels) => onChange({ ...value, fallbackModels })}
                choices={choices}
                disabled={disabled}
            />
        </RecordEditor>
    );
}
