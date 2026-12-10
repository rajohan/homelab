import type { MiraModel } from "@homelab/contracts/mira";

/**
 * Name a thinking level as the pickers show it.
 * @param level The level as the provider names it.
 * @returns The level with a capital first letter.
 */
export function thinkingName(level: string): string {
    return level.charAt(0).toUpperCase() + level.slice(1);
}

/**
 * Name the thinking level a model uses when none is chosen.
 * @param model The model, when known.
 * @returns The level, or "Model's own" when the provider does not say which it is.
 */
export function ownThinking(model: MiraModel | undefined): string {
    return model?.defaultReasoningEffort
        ? thinkingName(model.defaultReasoningEffort)
        : "Model's own";
}

/**
 * Offer the choice that keeps what another setting decides, showing that value.
 * @param value What the other setting decides, as the picker names it.
 * @param whose Whose choice it is, such as the model's own.
 * @returns A picker option whose closed picker shows the value alone and whose list
 * says whose choice it is.
 */
export function keptChoice(value: string, whose: string) {
    return { value: "", label: `${value} · ${whose}`, selected: value };
}

/** What the model catalog says about the default model. */
export interface ModelDefaults {
    readonly models: readonly MiraModel[];
    readonly defaultModel: string | null;
    readonly chosenModel: string | null;
    readonly chosenEffort: string | null;
}

/**
 * Work out the model and thinking level work runs on where it chose none, as the
 * backend does: the agent's pair when the work chose neither and the agent has a model,
 * else the default model, with Mira's default thinking level when the work chose
 * neither and that is the model it was chosen for.
 * @param settings What the work itself chose.
 * @param agent The agent the work answers as, if any.
 * @param defaults The model catalog, once loaded.
 * @returns The model and thinking level used where none is chosen, and whose they are.
 */
export function inheritedModel(
    settings: { readonly model?: string | null; readonly effort?: string | null },
    agent:
        | {
              readonly name: string;
              readonly model: string | null;
              readonly effort: string | null;
          }
        | undefined,
    defaults: ModelDefaults | undefined
) {
    const neither = !settings.model && !settings.effort;
    if (neither && agent?.model)
        return {
            model: agent.model,
            modelFrom: `${agent.name}'s model`,
            effort: agent.effort,
            effortFrom: agent.effort ? `${agent.name}'s level` : "model's own",
        };
    const model =
        settings.model ??
        defaults?.defaultModel ??
        defaults?.models.find((entry) => entry.isDefault)?.model ??
        null;
    const mira =
        neither && model === defaults?.chosenModel
            ? (defaults?.chosenEffort ?? null)
            : null;
    return {
        model,
        modelFrom: "default model",
        effort: mira,
        effortFrom: mira ? "Mira's default" : "model's own",
    };
}
