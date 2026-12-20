import type { MiraMemory } from "@homelab/contracts/mira";
import { FormField, Input, Switch } from "@homelab/ui";
import { useState } from "react";

import { api } from "../../api/client";
import { RecordEditor } from "../operations/RecordEditor";
import { useOperation } from "../operations/useOperation";
import { DashboardMarkdownField } from "./DashboardMarkdownField";

/**
 * Edit operator-owned persistent memory independently of message history.
 * @returns A version-checked editor using shared form controls.
 */
export function MemoryEditor({
    memory,
    onClose,
}: {
    readonly memory?: MiraMemory | undefined;
    readonly onClose: () => void;
}) {
    const [title, setTitle] = useState(memory?.title ?? "");
    const [content, setContent] = useState(memory?.content ?? "");
    const [general, setGeneral] = useState(memory?.general ?? false);
    const save = useOperation(() =>
        memory
            ? api.mira.memory.update.mutate({
                  id: memory.id,
                  version: memory.version,
                  title,
                  content,
                  general,
              })
            : api.mira.memory.create.mutate({ title, content, general })
    );
    return (
        <RecordEditor
            kind="memory"
            editing={!!memory}
            onClose={onClose}
            pending={save.isPending}
            error={save.error}
            dirty={
                title !== (memory?.title ?? "") ||
                content !== (memory?.content ?? "") ||
                general !== (memory?.general ?? false)
            }
            invalid={!title.trim()}
            onSave={() => save.mutateAsync(undefined)}
        >
            <FormField label="Title">
                <Input
                    value={title}
                    onChange={(event) => setTitle(event.target.value)}
                    required
                    maxLength={160}
                />
            </FormField>
            <DashboardMarkdownField
                label="What Mira should remember"
                value={content}
                onChange={setContent}
                maxLength={32_000}
                externalImages={memory ? "ask" : "show"}
            />
            <Switch
                label="Standing preference"
                description="Consider this first when memory is on. Standing preferences share 3,000 characters, most recently edited first."
                checked={general}
                onChange={setGeneral}
            />
        </RecordEditor>
    );
}
