import { ActivityPanel, QueryStatus } from "@homelab/ui";
import { Cpu } from "lucide-react";

import { EditorActions } from "../operations/EditorActions";
import { FallbackModel } from "./FallbackModel";
import { inheritedModel } from "./modelChoices";
import { ModelSettings } from "./ModelSettings";
import { type ChatSettingsProps, useChatSettings } from "./useChatSettings";

/** Keep quick model changes in the chat header, including offline context limits.
 * @param props - Current settings, live model catalog and the selected conversation or draft.
 * @returns A compact, validated model form with the standard editor actions.
 */
export function ChatModelForm(props: ChatSettingsProps) {
    const { choices, onClose } = props;
    const { draft, setDraft, original, save, submit } = useChatSettings(props);
    const { agents, catalog, models, fresh } = choices;
    const modelChanged =
        draft.model !== original.model ||
        draft.effort !== original.effort ||
        draft.serviceTier !== original.serviceTier;
    const agent = agents.data?.find((entry) => entry.id === draft.agent);
    const selectedId = inheritedModel(draft, agent, catalog.data).model;
    const selected = models.find((model) => model.model === selectedId);
    const supported =
        selected &&
        (!draft.effort ||
            selected.supportedReasoningEfforts.some(
                (entry) => entry.reasoningEffort === draft.effort
            )) &&
        (!draft.serviceTier ||
            selected.serviceTiers.some((entry) => entry.id === draft.serviceTier));
    // The context limit needs no catalog, so it can change while Mira is offline.
    const partnerChanged = draft.collaborationModel !== original.collaborationModel;
    const limitChanged = draft.contextLimit !== original.contextLimit;
    const fallbackModels = draft.fallbackModels ?? [];
    const fallbacksChanged =
        JSON.stringify(fallbackModels) !== JSON.stringify(original.fallbackModels ?? []);
    const canSave =
        (modelChanged || limitChanged || fallbacksChanged || partnerChanged) &&
        (!partnerChanged ||
            !draft.collaborationModel ||
            (fresh &&
                selectedId !== draft.collaborationModel &&
                models.some((m) => m.model === draft.collaborationModel))) &&
        (!modelChanged || (fresh && supported)) &&
        (!fallbacksChanged || fresh);
    return (
        <ActivityPanel title="Model for this chat" icon={Cpu} onClose={onClose}>
            <form
                className="grid grid-cols-1 gap-3"
                onSubmit={(event) => {
                    event.preventDefault();
                    if (!canSave || save.isPending) return;
                    void submit()
                        .then(onClose)
                        .catch(() => {});
                }}
            >
                {draft.agent && (
                    <QueryStatus query={agents} label="Loading agents…" source="Agents" />
                )}
                <ModelSettings
                    draft={draft}
                    setDraft={setDraft}
                    choices={choices}
                    disabled={save.isPending}
                />
                <FallbackModel
                    agent={draft.agent}
                    value={fallbackModels}
                    onChange={(next) => {
                        const { fallbackModels: _, ...rest } = draft;
                        setDraft(
                            next.length > 0 ? { ...rest, fallbackModels: next } : rest
                        );
                    }}
                    choices={choices}
                    disabled={save.isPending}
                />
                <EditorActions
                    label="Save settings"
                    pending={save.isPending}
                    disabled={!canSave}
                    onClose={onClose}
                    error={save.error}
                />
            </form>
        </ActivityPanel>
    );
}
