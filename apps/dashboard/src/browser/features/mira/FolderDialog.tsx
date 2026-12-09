import { ActionGroup, Button, ErrorNotice, FormField, Modal, Select } from "@homelab/ui";
import { Ban, Save } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { useFolders } from "./useChannels";

/**
 * File a conversation in one of the operator's folders, or take it out of its folder.
 * @returns A version-checked choice of folder.
 */
export function FolderDialog({
    conversation,
    onClose,
}: {
    readonly conversation: {
        readonly id: string;
        readonly version: number;
        readonly folderId?: string | null | undefined;
    };
    readonly onClose: () => void;
}) {
    const folders = useFolders();
    const [folder, setFolder] = useState(conversation.folderId ?? "");
    const file = useOperation(() =>
        api.mira.conversations.file.mutate({
            id: conversation.id,
            version: conversation.version,
            folder: folder || null,
        })
    );
    return (
        <Modal title="Move to folder" onClose={onClose} dismissible={!file.isPending}>
            <form
                className="space-y-4"
                onSubmit={(event) => {
                    event.preventDefault();
                    void file
                        .mutateAsync(undefined)
                        .then(onClose)
                        .catch(() => {});
                }}
            >
                {folders.data?.length === 0 && (
                    <p className="text-sm text-primary-300">
                        No folders yet. Add one with + next to Folders in the chat
                        history.
                    </p>
                )}
                <FormField label="Folder">
                    <Select
                        label="Folder"
                        value={folder}
                        disabled={file.isPending}
                        options={[
                            { value: "", label: "No folder" },
                            ...(folders.data ?? []).map((entry) => ({
                                value: entry.id,
                                label: entry.name,
                            })),
                        ]}
                        onChange={setFolder}
                    />
                </FormField>
                {(file.error ?? folders.error) && (
                    <ErrorNotice error={file.error ?? folders.error} />
                )}
                <ActionGroup>
                    <Button
                        icon={Ban}
                        variant="secondary"
                        disabled={file.isPending}
                        onClick={onClose}
                    >
                        Cancel
                    </Button>
                    <Button
                        icon={Save}
                        type="submit"
                        busy={file.isPending}
                        disabled={folder === (conversation.folderId ?? "")}
                    >
                        Move
                    </Button>
                </ActionGroup>
            </form>
        </Modal>
    );
}
