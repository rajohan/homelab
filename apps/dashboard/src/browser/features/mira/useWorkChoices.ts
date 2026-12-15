import { useAgents } from "./useAgents";
import { useChatModels } from "./useChatModels";

/** Read the specialist and model choices once per editor, including its fallback and inherited values.
 * @param enabled - Start both reads when the editor is needed.
 * @returns The source queries, model options and whether changing models is safe.
 */
export function useWorkChoices(enabled = true) {
    const agents = useAgents(enabled);
    const catalog = useChatModels(enabled);
    return {
        agents,
        catalog,
        models: catalog.data?.models ?? [],
        fresh: catalog.isSuccess && catalog.data.fresh,
    };
}

export type WorkChoices = ReturnType<typeof useWorkChoices>;
