import type { EditorChange, EditorStatus } from "@homelab/contracts/miraComputers";
import { ConfirmDialog, Notice } from "@homelab/ui";
import { ExternalLink } from "lucide-react";

/** Confirm the selected PC and scope without accepting a newer unseen profile.
 * @param props - The exact request, current revision, availability and dialog handlers.
 * @returns The confirmation with a preview for restore or extension approval.
 */
export function EditorChangeDialog({
    status,
    change,
    disabled,
    onClose,
    onConfirm,
}: {
    status: EditorStatus;
    change: EditorChange;
    disabled: boolean;
    onClose: () => void;
    onConfirm: () => Promise<void>;
}) {
    const extension =
        change.action === "extension"
            ? status.extensions.find((e) => e.id === change.extension)
            : undefined;
    const [title, label, description] = copy(change, !!status.capturedAt);
    const restore = change.action === "restore";
    return (
        <ConfirmDialog
            title={title}
            confirmLabel={label}
            variant="primary"
            description={description}
            confirmDisabled={disabled}
            onClose={onClose}
            onConfirm={onConfirm}
        >
            {disabled && (
                <Notice tone="warning">
                    The computer or profile changed. Close this dialog and check the
                    current selection.
                </Notice>
            )}
            {restore && (
                <div className="space-y-3">
                    <div className="flex flex-wrap gap-x-3 text-sm font-medium">
                        <span>{status.settings.length} settings</span>
                        <span>{status.extensions.length} extensions</span>
                    </div>
                    <ul className="max-h-[40dvh] divide-y divide-white/8 overflow-y-auto rounded-lg border border-primary-700 bg-surface-panel text-sm wrap-anywhere">
                        {status.settings.map((key) => (
                            <li key={key} className="px-3 py-2">
                                {key}
                            </li>
                        ))}
                        {status.extensions.map((ext) => (
                            <li
                                key={ext.id}
                                className="flex flex-wrap justify-between gap-x-3 px-3 py-2"
                            >
                                <span>{ext.id}</span>
                                <span className="text-primary-400">{ext.version}</span>
                            </li>
                        ))}
                    </ul>
                </div>
            )}
            {extension && (
                <a
                    href={`https://open-vsx.org/extension/${extension.id.replace(".", "/")}`}
                    rel="noopener noreferrer"
                    target="_blank"
                    className="inline-flex max-w-full items-center gap-2 text-sm wrap-anywhere text-accent-300 hover:text-accent-200"
                >
                    <span>
                        {extension.id} · {extension.version}
                    </span>
                    <ExternalLink size={15} aria-hidden="true" className="shrink-0" />
                </a>
            )}
        </ConfirmDialog>
    );
}

function copy(change: EditorChange, saved: boolean) {
    switch (change.action) {
        case "enable": {
            return [
                "Use this PC as the source?",
                "Start sync",
                saved
                    ? "The next valid profile will replace the saved copy. Restore it first if this is a new installation."
                    : "Send portable settings and extension names and versions to Main. New extensions need approval before installation on code-server.",
            ] as const;
        }
        case "disable": {
            return [
                "Stop editor sync?",
                "Stop sync",
                "The last valid profile stays available for restore. Installed extensions stay on Main.",
            ] as const;
        }
        case "restore": {
            return [
                "Restore on this PC?",
                "Restore",
                "Add missing settings and install missing extensions from the VS Code Marketplace. Existing values and versions stay in place. Sync stays off.",
            ] as const;
        }
        case "extension": {
            return change.allow
                ? ([
                      "Approve this extension?",
                      "Approve",
                      "Check the Open VSX publisher. This extension and future matching versions can run on Main. Removing it on Windows also removes installations managed by Homelab.",
                  ] as const)
                : ([
                      "Ignore this extension?",
                      "Ignore",
                      "Keep any existing installation on Main and stop syncing this extension.",
                  ] as const);
        }
    }
}
