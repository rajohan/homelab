import { type MiraChatSettings, miraContextLimits } from "@homelab/contracts/mira";
import { Badge, FormField, QueryStatus, Select } from "@homelab/ui";
import { useRef } from "react";

import {
    clearedModel,
    compatibleEffort,
    inheritedModel,
    keptChoice,
    keptShown,
    modelEntry,
    modelName,
    speedOptions,
    thinkingName,
    thinkingOptions,
} from "./modelChoices";
import { ModelSelect } from "./ModelSelect";
import { PartnerModel } from "./PartnerModel";
import type { ModelChoices } from "./useWorkChoices";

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
    reminder = false,
}: {
    readonly draft: MiraChatSettings;
    readonly setDraft: (settings: MiraChatSettings) => void;
    readonly choices: ModelChoices;
    readonly disabled?: boolean;
    readonly label?: string;
    readonly reminder?: boolean;
}) {
    const modelButton = useRef<HTMLButtonElement>(null);
    const { agents, catalog: query, models, fresh } = choices;
    const agent = agents?.data?.find((entry) => entry.id === draft.agent);
    const catalog = query.data;
    const kept = inheritedModel(draft, agent, catalog);
    // The model left open offers what clearing a chosen one leads to, not the chosen one.
    const cleared = clearedModel(draft, agent, catalog);
    const open = draft.model ? cleared.inherited : kept;
    const automatic = models.find((model) => model.model === open.model);
    const selected = modelEntry(models, kept.model);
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
    function changeLead(next: MiraChatSettings) {
        const { collaborationModel, ...single } = next;
        const lead = inheritedModel(next, agent, catalog).model;
        setDraft(collaborationModel && lead === collaborationModel ? single : next);
    }
    const unavailable = open.model
        ? `${modelName(models, open.model)} (unavailable)`
        : "Unavailable";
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
                <ModelSelect
                    triggerRef={modelButton}
                    label={label}
                    value={draft.model ?? ""}
                    disabled={!fresh || disabled}
                    models={models}
                    inherit={inherited}
                    onChange={(model) => {
                        if (!model) {
                            changeLead(cleared.settings);
                            return;
                        }
                        const next = modelEntry(models, model);
                        changeLead({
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
            <PartnerModel
                choices={choices}
                draft={draft}
                setDraft={setDraft}
                lead={selected?.model ?? kept.model}
                disabled={disabled}
            />
            <div className="peer/effort grid grid-cols-[repeat(auto-fit,minmax(min(100%,9.5rem),1fr))] gap-4 empty:hidden">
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
                {!reminder &&
                    selected &&
                    (selected.serviceTiers.length > 0 || !!draft.serviceTier) && (
                        <FormField label="Speed">
                            <Select
                                returnFocusRef={modelButton}
                                label="Response speed"
                                value={draft.serviceTier ?? ""}
                                disabled={!fresh || disabled || !selected}
                                options={speedOptions(selected, draft.serviceTier)}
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
            {!reminder && (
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
            )}
        </>
    );
}
