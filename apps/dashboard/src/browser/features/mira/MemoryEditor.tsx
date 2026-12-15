import type { MiraMemory } from "@homelab/contracts/mira";
import {
    ActionGroup,
    Button,
    ErrorNotice,
    FormField,
    Input,
    Inspector,
    Switch,
} from "@homelab/ui";
import { CircleX, Save } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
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
        <Inspector
            editor
            returnTo="memory"
            title={memory ? "Edit memory" : "New memory"}
            onClose={onClose}
            dismissible={!save.isPending}
        >
            <form
                className="space-y-4"
                onSubmit={(event) => {
                    event.preventDefault();
                    void save
                        .mutateAsync(undefined)
                        .then(onClose)
                        .catch(() => {});
                }}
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
                {save.error && <ErrorNotice error={save.error} />}
                <ActionGroup>
                    <Button
                        icon={CircleX}
                        variant="secondary"
                        disabled={save.isPending}
                        onClick={onClose}
                    >
                        Cancel
                    </Button>
                    <Button
                        icon={Save}
                        type="submit"
                        busy={save.isPending}
                        disabled={!title.trim()}
                    >
                        Save memory
                    </Button>
                </ActionGroup>
            </form>
        </Inspector>
    );
}
