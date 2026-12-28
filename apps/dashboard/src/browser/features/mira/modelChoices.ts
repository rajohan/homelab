import type { MiraAgent, MiraChatSettings, MiraModel } from "@homelab/contracts/mira";

/**
 * Name a Thinking choice as the pickers show it.
 * @param level The level as the provider names it.
 * @param model - When known, distinguish an unavailable inherited level.
 * @returns A readable label without changing the provider's saved identifier.
 */
export function thinkingName(level: string, model?: MiraModel): string {
    const label =
        level === "xhigh" ? "Extra high" : level.charAt(0).toUpperCase() + level.slice(1);
    return model && !compatibleEffort(model, level) ? label + " (unavailable)" : label;
}

type Choice = {
    value: string;
    label: string;
    selected?: string;
    source?: string;
    disabled?: boolean;
};

function choices(
    first: Choice | undefined,
    available: Choice[],
    saved: string | null | undefined,
    name = saved
) {
    // Provider IDs determine what will be saved. A repeated display name
    // may still represent two different models.
    const seen = new Set<string>();
    const options: Choice[] = [];
    for (const option of first ? [first, ...available] : available) {
        if (seen.has(option.value)) continue;
        seen.add(option.value);
        options.push(option);
    }
    if (saved && !seen.has(saved))
        options.push({ value: saved, label: `${name} (unavailable)`, disabled: true });
    const names = new Set<string>();
    const shared = new Set<string>();
    for (const { label } of options) {
        if (names.has(label)) shared.add(label);
        names.add(label);
    }
    return options.map((item) =>
        item.value && shared.has(item.label) && item.label !== item.value
            ? { ...item, label: item.label + " · " + item.value }
            : item
    );
}

/** Resolve a fixed model or the current default of the named provider.
 * @param models - Models actually listed by the executor.
 * @param choice - Saved model ID or provider reference.
 * @returns The matching catalog entry, without guessing a missing default.
 */
export function modelEntry(
    models: readonly MiraModel[] | undefined,
    choice: string | null | undefined
) {
    return choice?.startsWith("@")
        ? models?.find((m) => m.isDefault && "@" + m.provider === choice)
        : models?.find((m) => m.model === choice);
}

function providerName(id: string) {
    if (id === "chatgpt") return "ChatGPT";
    return id === "claude" ? "Claude" : id;
}

/** Display a saved selection even while its provider is unavailable.
 * @param models - Current catalog, if loaded.
 * @param choice - Model ID or provider reference.
 * @returns The concrete name when known, otherwise a readable selection.
 */
export function modelName(models: readonly MiraModel[] | undefined, choice: string) {
    const entry = modelEntry(models, choice);
    if (entry) return entry.displayName || entry.model;
    return choice.startsWith("@") ? providerName(choice.slice(1)) + " default" : choice;
}

/**
 * Offer the same model names in every picker and retain a missing saved value.
 * @param models - The provider catalog in display order.
 * @param saved - The explicit selection, if any.
 * @param inherit - The choice that removes the explicit selection, if applicable.
 * @param scope - Partners and fallbacks name specific models. Only the lead can follow a provider default.
 * @returns The inherited choice, offered models and any unavailable selection.
 */
export function modelOptions(
    models: readonly MiraModel[],
    saved: string | null | undefined,
    inherit?: Choice,
    scope: "primary" | "fallback" | "partner" = "primary"
) {
    const defaults =
        scope === "primary"
            ? models
                  .filter((m) => m.isDefault)
                  .map((m) => ({
                      value: "@" + m.provider,
                      label: "Use " + providerName(m.provider) + "'s default",
                      source: providerName(m.provider) + " default",
                      selected: m.displayName || m.model,
                  }))
            : [];
    return choices(
        inherit,
        [
            ...defaults,
            ...models.map((model) => ({
                value: model.model,
                label: model.displayName || model.model,
                ...(scope === "partner" && { source: providerName(model.provider) }),
            })),
        ],
        saved,
        saved && modelName(models, saved)
    );
}

/**
 * Keep a thinking level only when a newly chosen model offers it.
 * @param model - The new explicit model, if any.
 * @param effort - The previously selected level.
 * @returns The compatible level or null to use the model's own choice.
 */
export function compatibleEffort(
    model: MiraModel | undefined,
    effort: string | null | undefined
) {
    return effort &&
        model?.supportedReasoningEfforts.some((item) => item.reasoningEffort === effort)
        ? effort
        : null;
}

/**
 * Include a saved level even if the provider no longer offers it.
 * @param model - The selected model.
 * @param saved - The explicit thinking level, if any.
 * @param inherit - A level inherited from the agent or Mira instead of the model.
 * @returns Options for selecting a supported level or clearing the override.
 */
export function thinkingOptions(
    model: MiraModel,
    saved: string | null | undefined,
    inherit?: Choice
) {
    const own = keptChoice(ownThinking(model), "model settings");
    return choices(
        inherit ?? own,
        model.supportedReasoningEfforts.map(({ reasoningEffort: value }) => ({
            value,
            label: thinkingName(value),
        })),
        saved,
        saved && thinkingName(saved)
    );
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
 * Name the source once in the menu while showing the effective value when closed.
 * @param value - What a run inherits without a local override.
 * @param source - The setting to follow when clearing an explicit choice.
 * @returns The unpinned option, separate from each selectable provider ID.
 */
export function keptChoice(value: string, source: string) {
    return { value: "", label: "Use " + source, selected: value, source };
}

/** Keep automatic speed and explicit tiers distinct even when they resolve to the same value.
 * @param model - Model offering the speed choices.
 * @param saved - Optional pinned tier, including one the provider has since removed.
 * @returns One automatic choice followed by the available tiers and any missing selection.
 */
export function speedOptions(model: MiraModel, saved: string | null | undefined) {
    const tiers = model.serviceTiers.map(({ id, name }) => ({ value: id, label: name }));
    const speed =
        tiers.find((tier) => tier.value === model.defaultServiceTier)?.label ??
        model.defaultServiceTier ??
        "Standard";
    return choices(keptChoice(speed, "model settings"), tiers, saved);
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
    const kept = inheritedModel(settings, agent, defaults);
    const entry = modelEntry(defaults?.models, kept.model);
    const effort = settings.effort ?? kept.effort;
    return {
        ...settings,
        model: kept.model,
        effort: entry ? compatibleEffort(entry, effort) : effort,
    };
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
    if (neither && agent?.model) {
        const entry = modelEntry(defaults?.models, agent.model);
        const effort = entry ? compatibleEffort(entry, agent.effort) : agent.effort;
        return {
            model: entry?.model ?? agent.model,
            modelFrom: `${agent.name}'s model`,
            effort,
            effortFrom: effort ? `${agent.name}'s level` : "model settings",
        };
    }
    const model = settings.model
        ? (modelEntry(defaults?.models, settings.model)?.model ?? settings.model)
        : checkedModel(defaults);
    const selected = modelEntry(defaults?.models, defaults?.chosenModel);
    const level = selected
        ? compatibleEffort(selected, defaults?.chosenEffort)
        : defaults?.chosenEffort;
    const mira =
        neither && model === (selected?.model ?? defaults?.chosenModel)
            ? (level ?? null)
            : null;
    return {
        model,
        modelFrom: "Mira's model",
        effort: mira,
        effortFrom: mira ? "Mira's default" : "model settings",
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
        modelEntry(defaults?.models, defaults?.defaultModel)?.model ??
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
    // Keep following the specialist's provider when pinning just a level.
    const source =
        modelEntry(defaults?.models, agent?.model)?.model === shown.model
            ? agent?.model
            : null;
    if (source?.startsWith("@") && next.effort) return { ...next, model: source };
    if (
        checkedModel(defaults) === shown.model &&
        inheritedModel(next, agent, defaults).model === shown.model
    )
        return next;
    return { ...next, model: source ?? shown.model, effort: next.effort ?? shown.effort };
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
        settings.collaborationModel ||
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
        (effective.model
            ? modelName(catalog?.models, effective.model)
            : "Default model") +
            (settings.collaborationModel &&
            settings.collaborationModel !== effective.model
                ? " + " + modelName(catalog?.models, settings.collaborationModel)
                : ""),
        effort && thinkingName(effort, model),
    ]
        .filter(Boolean)
        .join(" · ");
}
