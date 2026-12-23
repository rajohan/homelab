import { useAgents } from "./useAgents";
import { useChatModels } from "./useChatModels";

/** Read the specialist and model choices once per editor, including its fallback and inherited values.
 * @param enabled - Start both reads when the editor is needed.
 * @returns The source queries, model options and whether changing models is safe.
 */
export function useWorkChoices(enabled = true) {
    const agents = useAgents(enabled);
    return { ...useModelChoices(enabled), agents };
}

/** Read just the model catalog for work that always runs as Mira.
 * @param enabled - Read when the model controls are visible.
 * @returns Model options, freshness and the underlying catalog query.
 */
export function useModelChoices(enabled = true) {
    const catalog = useChatModels(enabled);
    return {
        catalog,
        models: catalog.data?.models ?? [],
        fresh: catalog.isSuccess && catalog.data.fresh,
    };
}

export type WorkChoices = ReturnType<typeof useWorkChoices>;
export type ModelChoices = ReturnType<typeof useModelChoices> &
    Partial<Pick<WorkChoices, "agents">>;
