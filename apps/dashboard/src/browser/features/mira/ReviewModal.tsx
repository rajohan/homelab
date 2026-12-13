import { ErrorNotice, Modal } from "@homelab/ui";
import type { ReactNode } from "react";

/**
 * Hide stale controls on a failed refresh without losing a pending decision or typed answer.
 * @returns The current review or its read error inside the same dialog.
 */
export function ReviewModal({
    title,
    busy,
    refreshError,
    onClose,
    children,
}: {
    readonly title: string;
    readonly busy: boolean;
    readonly refreshError: Error | null;
    readonly onClose: () => void;
    readonly children: ReactNode;
}) {
    return (
        <Modal title={title} size="wide" onClose={onClose} dismissible={!busy}>
            {refreshError ? <ErrorNotice error={refreshError} /> : children}
        </Modal>
    );
}
