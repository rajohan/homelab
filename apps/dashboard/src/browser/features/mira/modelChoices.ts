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
 * Fill in the model and thinking level a conversation's next run takes where it chose
 * neither, for the header to show. That is shown, never saved: the editors work on what
 * the conversation itself chose.
 * @param settings What the conversation chose.
 * @param agent The agent who answers it, if any.
 * @param defaults The model catalog, once loaded.
 * @returns The settings with the model and thinking level the run takes.
 */
export function shownChoice<
    T extends { readonly model?: string | null; readonly effort?: string | null },
>(
    settings: T,
    agent: Parameters<typeof inheritedModel>[1],
    defaults: ModelDefaults | undefined
): T {
    if (settings.model || settings.effort) return settings;
    const kept = inheritedModel(settings, agent, defaults);
    return { ...settings, model: kept.model, effort: kept.effort };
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

/**
 * Choose a thinking level for the model the picker shows. Work that chooses a level no
 * longer takes the agent's pair, so a level chosen while the agent's model is shown
 * names that model too, and the work stays on it.
 * @param settings What the work chose.
 * @param effort The level chosen, or null to leave it open.
 * @param shown The model the picker shows the levels of.
 * @param agent The agent the work answers as, if any.
 * @param defaults The model catalog, once loaded.
 * @returns The settings with the level, and the shown model where the level would
 * otherwise move the work to another one.
 */
export function chosenEffort<
    T extends { readonly model?: string | null; readonly effort?: string | null },
>(
    settings: T,
    effort: string | null,
    shown: string,
    agent: Parameters<typeof inheritedModel>[1],
    defaults: ModelDefaults | undefined
): T {
    const next = { ...settings, effort };
    if (settings.model || !effort) return next;
    return inheritedModel(next, agent, defaults).model === shown
        ? next
        : { ...next, model: shown };
}

/**
 * What clearing a chosen model leads to: the model the work then inherits, and the
 * settings it keeps. The thinking level and speed stay only where that model offers
 * them, and a level dropped this way can hand the choice to the agent's pair.
 * @param settings What the work chose, its model included.
 * @param agent The agent the work answers as, if any.
 * @param defaults The model catalog, once loaded.
 * @returns The settings without a model, and the model and thinking level they inherit.
 */
export function clearedModel<
    T extends {
        readonly model?: string | null;
        readonly effort?: string | null;
        readonly serviceTier?: string | null;
    },
>(
    settings: T,
    agent: Parameters<typeof inheritedModel>[1],
    defaults: ModelDefaults | undefined
): { readonly settings: T; readonly inherited: ReturnType<typeof inheritedModel> } {
    const offered = (id: string | null) =>
        defaults?.models.find((entry) => entry.model === id);
    let effort = settings.effort ?? null;
    let inherited = inheritedModel({ model: null, effort }, agent, defaults);
    if (
        effort &&
        !offered(inherited.model)?.supportedReasoningEfforts.some(
            (entry) => entry.reasoningEffort === effort
        )
    ) {
        effort = null;
        inherited = inheritedModel({ model: null, effort }, agent, defaults);
    }
    const tier = settings.serviceTier ?? null;
    const serviceTier =
        tier && offered(inherited.model)?.serviceTiers.some((entry) => entry.id === tier)
            ? tier
            : null;
    return { settings: { ...settings, model: null, effort, serviceTier }, inherited };
}
