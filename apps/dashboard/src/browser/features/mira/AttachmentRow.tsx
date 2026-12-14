import { describeFile } from "@homelab/contracts/files";
import type { MiraAttachment } from "@homelab/contracts/mira";
import { Button, fileTypeIcons, formatMetric, IconButton } from "@homelab/ui";
import { X } from "lucide-react";

/**
 * Show a selected attachment with readable metadata, preview and a separate remove action.
 * @returns The same file row for the composer and attachment dialog.
 */
export function AttachmentRow({
    file,
    disabled,
    onPreview,
    onRemove,
}: {
    readonly file: MiraAttachment;
    readonly disabled: boolean;
    readonly onPreview: () => void;
    readonly onRemove: () => void;
}) {
    const presentation = describeFile(file);
    const Icon = fileTypeIcons[presentation.kind];
    return (
        <li className="flex min-w-0 items-center gap-1 rounded-lg border border-primary-700 bg-surface-card p-1">
            <Button
                variant="ghost"
                className="min-w-0 flex-1 justify-start gap-2 px-2 py-1 text-left"
                aria-label={`Preview ${file.name}`}
                onClick={onPreview}
            >
                <span className="flex size-9 shrink-0 items-center justify-center overflow-hidden rounded-md bg-primary-900">
                    <Icon size={18} aria-hidden="true" />
                </span>
                <span className="min-w-0">
                    <span className="block truncate text-sm">{file.name}</span>
                    <span className="block truncate text-xs font-normal text-primary-400">
                        {presentation.label}
                        {" · "}
                        {formatMetric(file.bytes, "bytes")}
                    </span>
                </span>
            </Button>
            <IconButton
                data-remove-attachment
                icon={X}
                label={`Remove ${file.name} from message`}
                disabled={disabled}
                onClick={onRemove}
            />
        </li>
    );
}
