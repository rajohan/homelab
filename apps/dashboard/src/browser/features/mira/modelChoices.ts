import type { MiraAgent, MiraChatSettings, MiraModel } from "@homelab/contracts/mira";

/**
 * Name a Thinking choice as the pickers show it.
 * @param level The level as the provider names it.
 * @returns A readable label without changing the provider's saved identifier.
 */
export function thinkingName(level: string): string {
    if (level === "xhigh") return "Extra high";
    return level.charAt(0).toUpperCase() + level.slice(1);
}

/**
 * List the Thinking choices in the provider's order.
 * @param model The model whose advertised choices to show.
 * @returns Only the Thinking options supplied by the provider.
 */
export function thinkingOptions(model: MiraModel) {
    return model.supportedReasoningEfforts.map(({ reasoningEffort: value }) => ({
        value,
        label: thinkingName(value),
    }));
}

/**
 * Name the Thinking choice a model uses when none is chosen.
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
 * The model the backend checks a thinking level or speed against when the settings name
 * no model: Mira's default, whatever the agent runs on.
 * @param defaults The model catalog, once loaded.
 * @returns That model, or null before the catalog has loaded.
 */
function checkedModel(defaults: ModelDefaults | undefined) {
    return (
        defaults?.defaultModel ??
        defaults?.models.find((entry) => entry.isDefault)?.model ??
        null
    );
}

/**
 * Keep the model and thinking level the pickers show when a thinking level or speed is
 * chosen while the model is left open. The backend checks such a choice against the
 * default model, and work that names a level no longer takes the agent's pair, so a
 * choice made while another model is shown names that model, and the level shown with it.
 * @param next The settings with the thinking level or speed chosen.
 * @param shown The model the pickers show, and the level they show when none is chosen.
 * @param agent The agent the work answers as, if any.
 * @param defaults The model catalog, once loaded.
 * @returns The settings, naming the shown model and level where the work would otherwise
 * run, or be checked, on another model.
 */
export function keptShown<
    T extends {
        readonly model?: string | null;
        readonly effort?: string | null;
        readonly serviceTier?: string | null;
    },
>(
    next: T,
    shown: { readonly model: string; readonly effort: string | null },
    agent: Parameters<typeof inheritedModel>[1],
    defaults: ModelDefaults | undefined
): T {
    if (next.model || (!next.effort && !next.serviceTier)) return next;
    if (
        checkedModel(defaults) === shown.model &&
        inheritedModel(next, agent, defaults).model === shown.model
    )
        return next;
    return { ...next, model: shown.model, effort: next.effort ?? shown.effort };
}

/**
 * What clearing a chosen model leads to: the model the work then inherits, and the
 * settings it keeps. The thinking level and speed stay only where that model offers
 * them, the speed only where Mira's default does too, and a level dropped this way can
 * hand the choice to the agent's pair.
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
    // The backend checks a speed left without a model against Mira's default, so the
    // speed stays only where that model offers it too.
    const tier = settings.serviceTier ?? null;
    const serviceTier =
        tier &&
        [inherited.model, checkedModel(defaults)].every((id) =>
            offered(id)?.serviceTiers.some((entry) => entry.id === tier)
        )
            ? tier
            : null;
    return { settings: { ...settings, model: null, effort, serviceTier }, inherited };
}

/** Leave untouched task defaults implicit so no empty conversation is created.
 * @param settings - Only the agent and model fields offered for a new task.
 * @returns Whether the operator chose a specific execution setting.
 */
export function hasWorkChoices(settings: MiraChatSettings) {
    return Boolean(
        settings.agent ||
        settings.model ||
        settings.effort ||
        settings.serviceTier ||
        settings.contextLimit
    );
}

/** Describe the next run without copying inherited settings into the work.
 * @param settings The work's saved choices.
 * @param agents The available profiles for this operator.
 * @param catalog The live model catalog, if connected.
 * @returns Agent, model and thinking level for a compact assignment summary.
 */
export function workSummary(
    settings: MiraChatSettings,
    agents: readonly MiraAgent[] | undefined,
    catalog: ModelDefaults | undefined
): string {
    const agent = agents?.find((entry) => entry.id === settings.agent);
    const effective = shownChoice(settings, agent, catalog);
    const model = catalog?.models.find((entry) => entry.model === effective.model);
    const effort = effective.effort ?? model?.defaultReasoningEffort;
    return [
        settings.agent ? (agent?.name ?? "Agent unavailable") : "Mira",
        model?.displayName || effective.model || "Default model",
        effort && thinkingName(effort),
    ]
        .filter(Boolean)
        .join(" · ");
}
