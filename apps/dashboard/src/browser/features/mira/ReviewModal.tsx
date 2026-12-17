import { Inspector, Modal, RetryNotice } from "@homelab/ui";
import type { UseQueryResult } from "@tanstack/react-query";
import type { ReactNode } from "react";

export interface ReviewControls {
    readonly current: Pick<UseQueryResult, "error" | "isFetching" | "refetch">;
    readonly onClose: () => void;
}

/**
 * Hide stale controls on a failed refresh without losing a pending decision or typed answer.
 * @returns The current review or its read error inside the same dialog.
 */
export function ReviewModal({
    title,
    inline = false,
    busy,
    current,
    onClose,
    children,
}: Omit<ReviewControls, "current"> & {
    readonly current?: ReviewControls["current"] | undefined;
    readonly title: string;
    readonly inline?: boolean;
    readonly busy: boolean;
    readonly children: ReactNode;
}) {
    const body = current?.error ? <RetryNotice query={current} /> : children;
    const options = { title, onClose, dismissible: !busy };
    return inline ? (
        <Inspector {...options}>{body}</Inspector>
    ) : (
        <Modal {...options} size="wide">
            {body}
        </Modal>
    );
}
