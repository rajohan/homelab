import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

/**
 * Keep unfinished progress on the board while the user inspects another task.
 * @param id - The selected task, if one has finished loading.
 * @returns A local composer for this task and the single pending submission for this board.
 */
export function useTaskProgress(id: string | undefined) {
    const [drafts, setDrafts] = useState<Record<string, string>>({});
    const add = useOperation((input: { taskId: string; text: string }) =>
        api.mira.tasks.addProgress.mutate(input)
    );
    const text = id ? (drafts[id] ?? "") : "";
    function update(value: string) {
        if (!id) return;
        setDrafts((current) => {
            const next = { ...current };
            if (value) next[id] = value;
            else delete next[id];
            return next;
        });
    }
    return {
        text,
        update,
        pending: add.isPending,
        error: add.variables?.taskId === id ? add.error : null,
        submit: () => {
            if (!id || add.isPending) return;
            // A delayed acknowledgement always clears the originating task.
            void add
                .mutateAsync({ taskId: id, text })
                .then(() => update(""))
                .catch(() => {});
        },
    };
}
