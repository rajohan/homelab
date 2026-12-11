import {
    type MiraChatSettings,
    miraContextLimits,
    type MiraModel,
} from "@homelab/contracts/mira";
import { FormField, Select } from "@homelab/ui";

import {
    clearedModel,
    inheritedModel,
    keptChoice,
    keptShown,
    type ModelDefaults,
    ownThinking,
    thinkingName,
} from "./modelChoices";
import { useAgents } from "./useAgents";
import { useChatModels } from "./useChatModels";

/**
 * Share the model, thinking, speed and context limit choices between Chat and
 * Automations. A choice left open shows what the work runs on instead.
 * @returns Controlled fields backed by the providers' model catalog.
 */
export function ModelSettings({
    draft,
    setDraft,
    models,
    fresh,
    disabled = false,
    label = "Chat model",
    defaults,
}: {
    readonly draft: MiraChatSettings;
    readonly setDraft: (settings: MiraChatSettings) => void;
    readonly models: MiraModel[];
    readonly fresh: boolean;
    readonly disabled?: boolean;
    readonly label?: string;
    /** Mira's defaults as they are being edited, in place of the saved ones. */
    readonly defaults?: ModelDefaults | undefined;
}) {
    const agent = useAgents().data?.find((entry) => entry.id === draft.agent);
    const catalog = useChatModels().data;
    const kept = inheritedModel(draft, agent, defaults ?? catalog);
    // The model left open offers what clearing a chosen one leads to, not the chosen one.
    const cleared = clearedModel(draft, agent, defaults ?? catalog);
    const open = draft.model ? cleared.inherited : kept;
    const automatic = models.find((model) => model.model === open.model);
    const selected = models.find((model) => model.model === (draft.model ?? kept.model));
    // Thinking left open uses the inherited level with the inherited model, else the
    // model's own.
    const keptEffort = draft.model ? null : kept.effort;
    const thinking = selected?.supportedReasoningEfforts.find(
        (entry) =>
            entry.reasoningEffort ===
            (draft.effort ?? keptEffort ?? selected.defaultReasoningEffort)
    );
    // The thinking option left open names the level it uses and whose it is.
    let keptThinking: { value: string; label: string; selected?: string } = {
        value: "",
        label: ownThinking(selected),
    };
    if (keptEffort) keptThinking = keptChoice(thinkingName(keptEffort), kept.effortFrom);
    else if (selected?.defaultReasoningEffort)
        keptThinking = keptChoice(ownThinking(selected), "model's own");
    const speed = selected?.serviceTiers.find(
        (entry) => entry.id === (draft.serviceTier ?? selected.defaultServiceTier)
    );
    // A choice left to another setting shows what that setting chose.
    const ownSpeed =
        selected?.serviceTiers.find((entry) => entry.id === selected.defaultServiceTier)
            ?.name ??
        selected?.defaultServiceTier ??
        "Standard";
    const modelOptions = [
        keptChoice(
            automatic
                ? automatic.displayName || automatic.model
                : `${open.model ?? "Model"} (unavailable)`,
            open.modelFrom
        ),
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
                        if (!model) {
                            setDraft(cleared.settings);
                            return;
                        }
                        const next = models.find((entry) => entry.model === model);
                        setDraft({
                            ...draft,
                            model,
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
                                    keptThinking,
                                    ...selected.supportedReasoningEfforts.map(
                                        (entry) => ({
                                            value: entry.reasoningEffort,
                                            label: thinkingName(entry.reasoningEffort),
                                        })
                                    ),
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
                                    setDraft(
                                        keptShown(
                                            { ...draft, effort: effort || null },
                                            { model: selected.model, effort: keptEffort },
                                            agent,
                                            defaults ?? catalog
                                        )
                                    )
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
                                    selected.defaultServiceTier
                                        ? keptChoice(ownSpeed, "model's own")
                                        : { value: "", label: ownSpeed },
                                    ...selected.serviceTiers.map((entry) => ({
                                        value: entry.id,
                                        label: entry.name,
                                    })),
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
                                    setDraft(
                                        keptShown(
                                            {
                                                ...draft,
                                                serviceTier: serviceTier || null,
                                            },
                                            { model: selected.model, effort: keptEffort },
                                            agent,
                                            defaults ?? catalog
                                        )
                                    )
                                }
                            />
                        </FormField>
                    )}
            </div>
            <FormField label="Compact context">
                <Select
                    label="Share of the context window filled before compaction"
                    value={draft.contextLimit ? String(draft.contextLimit) : ""}
                    disabled={disabled}
                    options={[
                        { value: "", label: "Provider's own point" },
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
