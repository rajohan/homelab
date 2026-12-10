import {
    type MiraChatSettings,
    miraContextLimits,
    type MiraModel,
} from "@homelab/contracts/mira";
import { FormField, Select } from "@homelab/ui";

/**
 * Share current ChatGPT model, capability and context limit choices between Chat and
 * Automations.
 * @returns Controlled fields backed by the native Codex model catalog.
 */
export function ModelSettings({
    draft,
    setDraft,
    models,
    defaultModel,
    fresh,
    disabled = false,
    label = "Chat model",
}: {
    readonly draft: MiraChatSettings;
    readonly setDraft: (settings: MiraChatSettings) => void;
    readonly models: MiraModel[];
    readonly defaultModel: string | null;
    readonly fresh: boolean;
    readonly disabled?: boolean;
    readonly label?: string;
}) {
    const automaticId = defaultModel ?? models.find((model) => model.isDefault)?.model;
    const automatic = models.find((model) => model.model === automaticId);
    const missingDefault = automaticId
        ? `Default · ${automaticId} (unavailable)`
        : "Default · unavailable";
    const selected = models.find((model) => model.model === (draft.model ?? automaticId));
    const thinking = selected?.supportedReasoningEfforts.find(
        (entry) =>
            entry.reasoningEffort === (draft.effort ?? selected.defaultReasoningEffort)
    );
    const speed = selected?.serviceTiers.find(
        (entry) => entry.id === (draft.serviceTier ?? selected.defaultServiceTier)
    );
    const modelOptions = [
        {
            value: "",
            label: automatic
                ? `Default · ${automatic.displayName || automatic.model}`
                : missingDefault,
        },
        ...models.map((model) => ({
            value: model.model,
            label: model.displayName || model.model,
        })),
    ];
    if (draft.model && !models.some((model) => model.model === draft.model))
        modelOptions.push({ value: draft.model, label: `${draft.model} (unavailable)` });

    return (
        <>
            <FormField label="Model">
                <Select
                    label={label}
                    value={draft.model ?? ""}
                    disabled={!fresh || disabled}
                    options={modelOptions}
                    onChange={(model) => {
                        const next = models.find(
                            (entry) => entry.model === (model || automaticId)
                        );
                        setDraft({
                            ...draft,
                            model: model || null,
                            effort: next?.supportedReasoningEfforts.some(
                                (entry) => entry.reasoningEffort === draft.effort
                            )
                                ? draft.effort
                                : null,
                            serviceTier: next?.serviceTiers.some(
                                (entry) => entry.id === draft.serviceTier
                            )
                                ? draft.serviceTier
                                : null,
                        });
                    }}
                />
            </FormField>
            <div className="grid gap-4 empty:hidden sm:grid-cols-2">
                {selected &&
                    (selected.supportedReasoningEfforts.length > 0 || !!draft.effort) && (
                        <FormField label="Thinking">
                            <Select
                                label="Thinking level"
                                value={draft.effort ?? ""}
                                disabled={!fresh || disabled || !selected}
                                options={[
                                    {
                                        value: "",
                                        label: selected?.defaultReasoningEffort
                                            ? `Default (${selected.defaultReasoningEffort})`
                                            : "Default",
                                    },
                                    ...(selected?.supportedReasoningEfforts.map(
                                        (entry) => ({
                                            value: entry.reasoningEffort,
                                            label:
                                                entry.reasoningEffort
                                                    .charAt(0)
                                                    .toUpperCase() +
                                                entry.reasoningEffort.slice(1),
                                        })
                                    ) ?? []),
                                    ...(draft.effort && !thinking
                                        ? [
                                              {
                                                  value: draft.effort,
                                                  label: `${draft.effort} (unavailable)`,
                                                  disabled: true,
                                              },
                                          ]
                                        : []),
                                ]}
                                onChange={(effort) =>
                                    setDraft({ ...draft, effort: effort || null })
                                }
                            />
                        </FormField>
                    )}
                {selected &&
                    (selected.serviceTiers.length > 0 || !!draft.serviceTier) && (
                        <FormField label="Speed">
                            <Select
                                label="Response speed"
                                value={draft.serviceTier ?? ""}
                                disabled={!fresh || disabled || !selected}
                                options={[
                                    {
                                        value: "",
                                        label: selected?.defaultServiceTier
                                            ? `Default (${selected.serviceTiers.find((entry) => entry.id === selected.defaultServiceTier)?.name ?? selected.defaultServiceTier})`
                                            : "Standard",
                                    },
                                    ...(selected?.serviceTiers.map((entry) => ({
                                        value: entry.id,
                                        label: entry.name,
                                    })) ?? []),
                                    ...(draft.serviceTier && !speed
                                        ? [
                                              {
                                                  value: draft.serviceTier,
                                                  label: `${draft.serviceTier} (unavailable)`,
                                                  disabled: true,
                                              },
                                          ]
                                        : []),
                                ]}
                                onChange={(serviceTier) =>
                                    setDraft({
                                        ...draft,
                                        serviceTier: serviceTier || null,
                                    })
                                }
                            />
                        </FormField>
                    )}
            </div>
            <FormField
                label="Compact context"
                description="The conversation is summarised once it fills this share of the model's context window, or by default at the model's own point. Lower uses fewer tokens per message but keeps less of the conversation word for word."
            >
                <Select
                    label="Share of the context window filled before compaction"
                    value={draft.contextLimit ? String(draft.contextLimit) : ""}
                    disabled={disabled}
                    options={[
                        { value: "", label: "Model default" },
                        ...miraContextLimits.map((limit) => ({
                            value: String(limit),
                            label: `At ${limit}%`,
                        })),
                    ]}
                    onChange={(value) => {
                        const { contextLimit: _, ...rest } = draft;
                        const limit = miraContextLimits.find(
                            (entry) => String(entry) === value
                        );
                        setDraft(limit ? { ...rest, contextLimit: limit } : rest);
                    }}
                />
            </FormField>
        </>
    );
}
