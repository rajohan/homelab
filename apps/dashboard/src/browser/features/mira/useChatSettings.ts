import type { MiraChatSettings } from "@homelab/contracts/mira";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import type { WorkChoices } from "./useWorkChoices";

export type ChatSettingsProps = {
    readonly destination:
        | { id: string; version: number }
        | { id: string; saveDraft: (settings: MiraChatSettings) => void };
    readonly settings: MiraChatSettings;
    readonly choices: WorkChoices;
    readonly onClose: () => void;
};

/** Edit the exact conversation revision or first-message draft the operator opened.
 * @param props - Starting settings and destination shared by the model and chat forms.
 * @returns Editable settings and the pending state, error and save operation for that revision.
 */
export function useChatSettings({ settings, destination }: ChatSettingsProps) {
    const [original] = useState({ settings, destination });
    const [draft, setDraft] = useState(settings);
    const save = useOperation((target: { id: string; version: number }, signal) =>
        api.mira.conversations.settings.mutate({ ...target, settings: draft }, { signal })
    );
    async function submit() {
        const { destination: target } = original;
        if ("saveDraft" in target) target.saveDraft(draft);
        else await save.mutateAsync(target);
    }
    return { draft, setDraft, original: original.settings, submit, save };
}
