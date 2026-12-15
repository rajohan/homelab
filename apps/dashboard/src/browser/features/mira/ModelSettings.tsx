import { type MiraChatSettings, miraContextLimits } from "@homelab/contracts/mira";
import { Badge, FormField, QueryStatus, Select } from "@homelab/ui";
import { useRef } from "react";

import {
    clearedModel,
    compatibleEffort,
    inheritedModel,
    keptChoice,
    keptShown,
    modelOptions,
    thinkingName,
    thinkingOptions,
} from "./modelChoices";
import type { WorkChoices } from "./useWorkChoices";

/**
 * Share the model, thinking, speed and context limit choices between Chat and
 * Automations. A choice left open shows what the work runs on instead.
 * @returns Controlled fields backed by the providers' model catalog.
 */
export function ModelSettings({
    draft,
    setDraft,
    choices,
    disabled = false,
    label = "Chat model",
}: {
    readonly draft: MiraChatSettings;
    readonly setDraft: (settings: MiraChatSettings) => void;
    readonly choices: WorkChoices;
    readonly disabled?: boolean;
    readonly label?: string;
}) {
    const modelButton = useRef<HTMLButtonElement>(null);
    const { agents, catalog: query, models, fresh } = choices;
    const agent = agents.data?.find((entry) => entry.id === draft.agent);
    const catalog = query.data;
    const kept = inheritedModel(draft, agent, catalog);
    // The model left open offers what clearing a chosen one leads to, not the chosen one.
    const cleared = clearedModel(draft, agent, catalog);
    const open = draft.model ? cleared.inherited : kept;
    const automatic = models.find((model) => model.model === open.model);
    const selected = models.find((model) => model.model === (draft.model ?? kept.model));
    // Thinking left open uses the inherited level with the inherited model, else the
    // model's own.
    const automaticPair =
        draft.effort && !draft.model ? inheritedModel({}, agent, catalog) : kept;
    const keptEffort = automaticPair.effort;
    const keptThinking = keptEffort
        ? keptChoice(
              thinkingName(
                  keptEffort,
                  models.find((entry) => entry.model === automaticPair.model)
              ),
              automaticPair.effortFrom
          )
        : undefined;
    const speed = selected?.serviceTiers.find(
        (entry) => entry.id === (draft.serviceTier ?? selected.defaultServiceTier)
    );
    // A choice left to another setting shows what that setting chose.
    const ownSpeed =
        selected?.serviceTiers.find((entry) => entry.id === selected.defaultServiceTier)
            ?.name ??
        selected?.defaultServiceTier ??
        "Standard";
    const unavailable = open.model ? `${open.model} (unavailable)` : "Unavailable";
    const inherited = keptChoice(
        automatic ? automatic.displayName || automatic.model : unavailable,
        open.modelFrom
    );
    return (
        <>
            <QueryStatus query={query} label="Loading models…" source="Models" />
            <FormField
                label={
                    <span className="inline-flex flex-wrap items-center gap-2">
                        Model{" "}
                        {query.isSuccess && !fresh && (
                            <Badge tone="warning">Mira offline</Badge>
                        )}
                    </span>
                }
            >
                <Select
                    triggerRef={modelButton}
                    label={label}
                    value={draft.model ?? ""}
                    disabled={!fresh || disabled}
                    options={modelOptions(models, draft.model, inherited)}
                    onChange={(model) => {
                        if (!model) {
                            setDraft(cleared.settings);
                            return;
                        }
                        const next = models.find((entry) => entry.model === model);
                        setDraft({
                            ...draft,
                            model,
                            effort: compatibleEffort(next, draft.effort),
                            serviceTier: next?.serviceTiers.some(
                                (entry) => entry.id === draft.serviceTier
                            )
                                ? draft.serviceTier
                                : null,
                        });
                    }}
                />
            </FormField>
            <div className="grid grid-cols-1 gap-4 empty:hidden sm:grid-cols-2 [&>:only-child]:col-span-full">
                {selected &&
                    (selected.supportedReasoningEfforts.length > 0 ||
                        !!draft.effort ||
                        !!keptEffort) && (
                        <FormField label="Thinking">
                            <Select
                                returnFocusRef={modelButton}
                                label="Thinking level"
                                value={draft.effort ?? ""}
                                disabled={!fresh || disabled || !selected}
                                options={thinkingOptions(
                                    selected,
                                    draft.effort,
                                    keptThinking
                                )}
                                onChange={(effort) =>
                                    setDraft(
                                        keptShown(
                                            { ...draft, effort: effort || null },
                                            { model: selected.model, effort: keptEffort },
                                            agent,
                                            catalog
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
                                returnFocusRef={modelButton}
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
                                            catalog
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
                        { value: "", label: "Provider default" },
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
