import { describeFile } from "@homelab/contracts/files";
import type { MiraAttachment } from "@homelab/contracts/mira";
import { Button, FileMarker, formatMetric, IconButton } from "@homelab/ui";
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
    return (
        <>
            <Button
                variant="ghost"
                className="min-w-0 flex-1 justify-start gap-2 px-2 py-1 text-left"
                title={file.name}
                aria-label={`Preview ${file.name}`}
                onClick={onPreview}
            >
                <FileMarker kind={presentation.kind} />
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
        </>
    );
}
