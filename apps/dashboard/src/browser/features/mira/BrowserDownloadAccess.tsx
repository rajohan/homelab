import { ActionGroup, Button, ErrorNotice, Modal } from "@homelab/ui";
import { Download } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

/** Choose which current site Mira may use for chat attachments during this browser session.
 * @returns The shared operator dialog for granting or withdrawing access.
 */
export function BrowserDownloadAccess({
    id,
    epoch,
    origin,
    allowed,
    onClose,
}: {
    readonly id: string;
    readonly epoch: string;
    readonly origin: string | null;
    readonly allowed: string | null;
    readonly onClose: () => void;
}) {
    const change = useOperation(
        (value: string | null, signal) =>
            api.mira.browser.downloadPermission.mutate(
                { id, epoch, origin: value },
                { signal }
            ),
        onClose
    );
    const same = origin !== null && origin === allowed;
    return (
        <Modal title="Mira’s download access" icon={Download} onClose={onClose}>
            <div className="space-y-4">
                {origin && (
                    <p className="text-sm wrap-anywhere text-primary-200">
                        {same ? (
                            <>
                                Mira can save files from <strong>{origin}</strong> in this
                                chat until this browser session ends.
                            </>
                        ) : (
                            <>
                                Allow Mira to save files from <strong>{origin}</strong> in
                                this chat until this browser session ends?
                            </>
                        )}
                    </p>
                )}
                {allowed && !same && (
                    <p className="text-sm wrap-anywhere text-primary-300">
                        Current site · {allowed}
                    </p>
                )}
                {change.error && <ErrorNotice error={change.error} />}
                <ActionGroup>
                    {allowed ? (
                        <Button
                            variant="danger"
                            disabled={change.isPending}
                            onClick={() => change.mutate(null)}
                        >
                            Remove access
                        </Button>
                    ) : (
                        <Button variant="secondary" onClick={onClose}>
                            Cancel
                        </Button>
                    )}
                    {origin && !same ? (
                        <Button
                            disabled={change.isPending}
                            onClick={() => change.mutate(origin)}
                        >
                            {allowed ? "Switch to this site" : "Allow this site"}
                        </Button>
                    ) : (
                        <Button variant="secondary" onClick={onClose}>
                            Close
                        </Button>
                    )}
                </ActionGroup>
            </div>
        </Modal>
    );
}
