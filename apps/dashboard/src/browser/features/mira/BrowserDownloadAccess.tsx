import { ActionGroup, Button, ErrorNotice, Modal } from "@homelab/ui";
import { CircleX, Download, ShieldCheck, ShieldMinus, X } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

/** Choose which current site the agent may use for chat attachments during this browser session.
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
        <Modal title="Agent download access" icon={Download} onClose={onClose}>
            <div className="space-y-4">
                {origin && (
                    <p className="text-sm wrap-anywhere text-primary-200">
                        {same ? (
                            <>
                                The agent can save files from <strong>{origin}</strong> in
                                this chat until this browser session ends.
                            </>
                        ) : (
                            <>
                                Allow the agent to save files from{" "}
                                <strong>{origin}</strong> in this chat until this browser
                                session ends?
                            </>
                        )}
                    </p>
                )}
                {allowed && !same && (
                    <p className="text-sm wrap-anywhere text-primary-300">
                        Currently allowed · {allowed}
                    </p>
                )}
                {change.error && <ErrorNotice error={change.error} />}
                <ActionGroup>
                    {allowed ? (
                        <Button
                            icon={ShieldMinus}
                            variant="danger"
                            disabled={change.isPending}
                            busy={change.isPending && change.variables === null}
                            onClick={() => change.mutate(null)}
                        >
                            Remove access
                        </Button>
                    ) : (
                        <Button icon={CircleX} variant="secondary" onClick={onClose}>
                            Cancel
                        </Button>
                    )}
                    {origin && !same ? (
                        <Button
                            icon={ShieldCheck}
                            disabled={change.isPending}
                            busy={change.isPending && change.variables === origin}
                            onClick={() => change.mutate(origin)}
                        >
                            {allowed ? "Switch to this site" : "Allow this site"}
                        </Button>
                    ) : (
                        <Button icon={X} variant="secondary" onClick={onClose}>
                            Close
                        </Button>
                    )}
                </ActionGroup>
            </div>
        </Modal>
    );
}
