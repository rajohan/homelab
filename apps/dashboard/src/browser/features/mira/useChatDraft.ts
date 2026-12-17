import type {
    MiraAttachment,
    MiraChatSettings,
    MiraReviewReference,
    MiraReviewTarget,
    MiraStepTarget,
} from "@homelab/contracts/mira";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { messageFileLimit } from "./uploadChatAttachment";

type ReviewDraft = { target: MiraReviewTarget; reference: MiraReviewReference };
type Draft = {
    review?: ReviewDraft | undefined;
    target?: MiraStepTarget | undefined;
    text: string;
    attachments: MiraAttachment[];
    settings?: MiraChatSettings;
};
const empty: Draft = { text: "", attachments: [] };

/** Retain unsent text and selected file references in this dashboard session across chat navigation.
 * @param id - Stable identity of the conversation, including a first message before creation.
 * @returns The local draft and operations for editing or clearing it.
 */
export function useChatDraft(id: string) {
    const client = useQueryClient();
    const key = ["mira-draft", id];
    const [draft, setDraft] = useState(() => client.getQueryData<Draft>(key) ?? empty);
    const update = (changes: Partial<Draft>) => {
        const next = client.setQueryData<Draft>(key, (current) => ({
            ...(current ?? draft),
            ...changes,
        }))!;
        setDraft(next);
    };
    return {
        ...draft,
        setTarget: (target: MiraStepTarget | undefined) =>
            update({ target, review: undefined }),
        setReview: (review: ReviewDraft | undefined) =>
            update({ review, target: undefined }),
        setText: (text: string) => update({ text }),
        // Joins words to the text as it is now, also when it was typed after the caller
        // last rendered. Text that would pass the limit is left as it is.
        appendText: (note: string, limit: number) => {
            const text = client.getQueryData<Draft>(key)?.text ?? draft.text;
            const next = text ? `${text}\n\n${note}` : note;
            if (next.length <= limit) update({ text: next });
        },
        setSettings: (settings: MiraChatSettings) => update({ settings }),
        setAttachments: (attachments: MiraAttachment[]) => update({ attachments }),
        addFile: (file: MiraAttachment) => {
            const files =
                client.getQueryData<Draft>(key)?.attachments ?? draft.attachments;
            if (
                files.length < messageFileLimit &&
                !files.some((entry) => entry.id === file.id)
            )
                update({ attachments: [...files, file] });
        },
        clear: () => {
            client.removeQueries({ queryKey: key, exact: true });
            setDraft(empty);
        },
    };
}
